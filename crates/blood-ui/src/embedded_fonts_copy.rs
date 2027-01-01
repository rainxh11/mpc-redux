//! Copy-only admission. This must never produce a FontBatch for GDI.
use super::{FontError, MAX_FONTS, MAX_FONT_BYTES, MAX_TOTAL_BYTES};
use crate::demux_mkv::FontAttachment;
use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

unsafe extern "C" {
    fn redux_embedded_font_validate(data:*const u8, data_len:usize, name:*const u8, name_len:usize, mime:*const u8, mime_len:usize)->u32;
    fn redux_embedded_font_copy_envelope(data:*const u8, data_len:usize, name:*const u8, name_len:usize, mime:*const u8, mime_len:usize)->u32;
}

struct Outline { operations: usize }
impl OutlineBuilder for Outline {
    fn move_to(&mut self,_:f32,_:f32) { self.operations = self.operations.saturating_add(1); }
    fn line_to(&mut self,_:f32,_:f32) { self.operations = self.operations.saturating_add(1); }
    fn quad_to(&mut self,_:f32,_:f32,_:f32,_:f32) { self.operations = self.operations.saturating_add(1); }
    fn curve_to(&mut self,_:f32,_:f32,_:f32,_:f32,_:f32,_:f32) { self.operations = self.operations.saturating_add(1); }
    fn close(&mut self) { self.operations = self.operations.saturating_add(1); }
}
fn be16(b:&[u8], o:usize)->Option<u16> { Some(u16::from_be_bytes(b.get(o..o.checked_add(2)?)?.try_into().ok()?)) }
fn be32(b:&[u8], o:usize)->Option<u32> { Some(u32::from_be_bytes(b.get(o..o.checked_add(4)?)?.try_into().ok()?)) }

fn validate_layout(table:&ttf_parser::opentype_layout::LayoutTable<'_>,position:bool)->Option<()> {
    let language=|lang:ttf_parser::opentype_layout::LanguageSystem<'_>| -> Option<()> {
        if lang.required_feature.is_some_and(|i|i>=table.features.len()) {return None;}
        for i in lang.feature_indices {if i>=table.features.len() {return None;}}
        Some(())
    };
    for i in 0..table.scripts.len() {
        let script=table.scripts.get(i)?;
        if let Some(default)=script.default_language {language(default)?;}
        for j in 0..script.languages.len() { language(script.languages.get(j)?)?; }
    }
    for i in 0..table.features.len() {
        let feature=table.features.get(i)?;
        for lookup in feature.lookup_indices { if lookup>=table.lookups.len() { return None; } }
    }
    for i in 0..table.lookups.len() {
        let lookup=table.lookups.get(i)?;
        for j in 0..lookup.subtables.len() {
            if position { lookup.subtables.get::<ttf_parser::gpos::PositioningSubtable<'_>>(j)?; }
            else { lookup.subtables.get::<ttf_parser::gsub::SubstitutionSubtable<'_>>(j)?; }
        }
    }
    Some(())
}

// Bound composite recursion before asking the font parser to expand outlines.
// Offsets and component IDs are validated without rendering or installing.
fn composite_graph(glyf:&[u8],offsets:&[usize])->Option<()> {
    let count=offsets.len().checked_sub(1)?;
    let mut edges=vec![Vec::<usize>::new();count];
    let mut weights=vec![1usize;count];
    let mut references=0usize;
    for i in 0..count {
        let glyph=glyf.get(offsets[i]..offsets[i+1])?;
        if glyph.is_empty() { continue; }
        if glyph.len()<10 { return None; }
        let contours=be16(glyph,0)?;
        weights[i]=glyph.len().max(1);
        if contours>0 && contours<0x8000 {
            let contours=usize::from(contours);
            if contours>1024 { return None; }
            let last=10usize.checked_add((contours-1).checked_mul(2)?)?;
            let points=usize::from(be16(glyph,last)?).checked_add(1)?;
            if points>8192 { return None; }
            weights[i]=weights[i].checked_add(points.checked_mul(4)?)?;
        }
        if contours==0 {
            let instructions=usize::from(be16(glyph,10)?);
            if instructions>glyph.len().checked_sub(12)? { return None; }
        } else if contours==0xffff {
            let mut p=10usize; let mut more=true; let mut has_instructions=false;
            while more {
                let flags=be16(glyph,p)?; let child=usize::from(be16(glyph,p.checked_add(2)?)?);
                if child>=count || flags&0xe010!=0 { return None; }
                if [0x0008,0x0040,0x0080].into_iter().filter(|bit|flags&bit!=0).count()>1 { return None; }
                references=references.checked_add(1)?;
                if references>16384 || edges[i].len()>=256 { return None; }
                edges[i].push(child);
                p=p.checked_add(4)?.checked_add(if flags&1!=0 {4} else {2})?;
                p=p.checked_add(if flags&8!=0 {2} else if flags&0x40!=0 {4} else if flags&0x80!=0 {8} else {0})?;
                if p>glyph.len() { return None; }
                more=flags&0x20!=0; has_instructions|=flags&0x100!=0;
            }
            if has_instructions {
                let instructions=usize::from(be16(glyph,p)?); p=p.checked_add(2)?;
                if instructions>glyph.len().checked_sub(p)? { return None; }
            }
        } else if contours>=0x8000 { return None; }
    }
    fn cost(i:usize,depth:usize,edges:&[Vec<usize>],weights:&[usize],state:&mut [u8],costs:&mut [usize])->Option<usize> {
        if depth>=32 || state[i]==1 { return None; }
        if state[i]==2 { return Some(costs[i]); }
        state[i]=1; let mut total=weights[i];
        for &child in &edges[i] { total=total.checked_add(cost(child,depth+1,edges,weights,state,costs)?)?; if total>1_000_000 { return None; } }
        state[i]=2; costs[i]=total; Some(total)
    }
    let mut state=vec![0u8;count]; let mut costs=vec![0usize;count]; let mut total=0usize;
    for i in 0..count { total=total.checked_add(cost(i,0,&edges,&weights,&mut state,&mut costs)?)?; if total>16_000_000 { return None; } }
    Some(())
}

fn truetype_structure(bytes:&[u8])->Option<()> {
    let face=Face::parse(bytes,0).ok()?;
    let tables=face.tables(); let raw=face.raw_face();
    let glyf=raw.table(Tag::from_bytes(b"glyf"))?;
    let loca=raw.table(Tag::from_bytes(b"loca"))?;
    let head=raw.table(Tag::from_bytes(b"head"))?;
    tables.glyf.as_ref()?; tables.hmtx.as_ref()?; tables.cmap.as_ref()?;
    tables.name.as_ref()?; tables.os2.as_ref()?; tables.post.as_ref()?;
    for (tag, valid) in [(b"GDEF",tables.gdef.is_some()),(b"GPOS",tables.gpos.is_some()),
        (b"GSUB",tables.gsub.is_some()),(b"fvar",tables.fvar.is_some()),
        (b"gvar",tables.gvar.is_some()),(b"HVAR",tables.hvar.is_some()),
        (b"MVAR",tables.mvar.is_some()),(b"STAT",tables.stat.is_some())] {
        if raw.table(Tag::from_bytes(tag)).is_some() && !valid { return None; }
    }
    if let Some(table)=tables.gpos.as_ref() { validate_layout(table,true)?; }
    if let Some(table)=tables.gsub.as_ref() { validate_layout(table,false)?; }
    let glyphs=usize::from(face.number_of_glyphs());
    if glyphs == 0 || glyphs > 4096 { return None; }
    let long=match be16(head,50)? { 0=>false,1=>true,_=>return None };
    let offset=|i:usize| -> Option<usize> {
        if long { usize::try_from(be32(loca,i.checked_mul(4)?)?).ok() }
        else { usize::from(be16(loca,i.checked_mul(2)?)?).checked_mul(2) }
    };
    if offset(0)? != 0 { return None; }
    let mut offsets=Vec::with_capacity(glyphs+1);
    for i in 0..=glyphs {
        let end=offset(i)?;
        if end>glyf.len() || offsets.last().is_some_and(|&old|end<old) { return None; }
        offsets.push(end);
    }
    composite_graph(glyf,&offsets)?;
    let mut previous=0usize;
    let mut outline=Outline { operations:0 };
    for i in 0..glyphs {
        let end=offsets[i+1];
        face.glyph_hor_advance(GlyphId(i as u16))?;
        if end>previous {
            if end-previous<10 { return None; }
            let contours=be16(glyf,previous)?;
            if contours!=0 && face.outline_glyph(GlyphId(i as u16),&mut outline).is_none() { return None; }
            if outline.operations>1_000_000 { return None; }
        }
        previous=end;
    }
    Some(())
}

/// Validate an immutable resource for byte-preserving copy. It is not safe to
/// install or render the resource based on this decision.
pub(crate) fn validate_bytes_for_copy(bytes:&[u8], name:&str, mime:&str)->bool {
    if bytes.is_empty() || bytes.len()>MAX_FONT_BYTES { return false; }
    let args=(bytes.as_ptr(),bytes.len(),name.as_ptr(),name.len(),mime.as_ptr(),mime.len());
    // SAFETY: all borrowed byte slices remain live and immutable for each call.
    if unsafe { redux_embedded_font_validate(args.0,args.1,args.2,args.3,args.4,args.5) } != 0 { return true; }
    if unsafe { redux_embedded_font_copy_envelope(args.0,args.1,args.2,args.3,args.4,args.5) } != 1 { return false; }
    truetype_structure(bytes).is_some()
}

pub(crate) fn validate_for_copy(data:&[u8],fonts:&[FontAttachment])->Result<(),FontError> {
    if fonts.len()>MAX_FONTS { return Err(FontError::TooMany); }
    let mut total=0usize;
    for font in fonts {
        if font.size==0 || font.size>MAX_FONT_BYTES { return Err(FontError::TooLarge); }
        total=total.checked_add(font.size).ok_or(FontError::TooLarge)?;
        if total>MAX_TOTAL_BYTES { return Err(FontError::TooLarge); }
        let end=font.offset.checked_add(font.size).ok_or(FontError::InvalidRange)?;
        let bytes=data.get(font.offset..end).ok_or(FontError::InvalidRange)?;
        if !validate_bytes_for_copy(bytes,&font.name,&font.mime) { return Err(FontError::InvalidFont); }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::{Path,PathBuf},process::Command};

    fn font()->Vec<u8> {
        let manifest=std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(||std::env::current_dir().unwrap());
        std::fs::read(manifest.join("../../ui-design-system/FontPlan/fonts/Geist/Geist.ttf")).expect("repository Geist font")
    }
    unsafe extern "C" {
        fn redux_mux_mkv_track_uids(data:*const u8,len:usize,out:*mut u64,out_len:usize)->i64;
        fn redux_mux_mkv_dsm_tag_rows(data:*const u8,len:usize,tracks:*const u64,tracks_len:usize,out:*mut u64,out_len:usize)->i64;
        fn redux_mux_mkv_track_languages(data:*const u8,len:usize,out:*mut i64,out_len:usize)->i64;
    }
    fn tags(data:&[u8])->Vec<(u64,u64,Vec<u8>)> {
        let mut tracks=[0u64;256];
        let n=unsafe {redux_mux_mkv_track_uids(data.as_ptr(),data.len(),tracks.as_mut_ptr(),tracks.len())};
        assert!(n>0 && n<=256);
        let mut rows=[0u64;4096];
        let n=unsafe {redux_mux_mkv_dsm_tag_rows(data.as_ptr(),data.len(),tracks.as_ptr(),n as usize,rows.as_mut_ptr(),rows.len())};
        assert!(n>=0 && n<=1024);
        let mut result=Vec::new();
        for row in rows[..n as usize*4].chunks_exact(4) {
            let start=row[2] as usize; let end=start+row[3] as usize;
            result.push((row[0],row[1],data[start..end].to_vec()));
        }
        result.sort(); result
    }
    fn language_presence(data:&[u8])->Vec<i64> {
        let mut rows=[0i64;768];
        let n=unsafe {redux_mux_mkv_track_languages(data.as_ptr(),data.len(),rows.as_mut_ptr(),rows.len())};
        assert!(n>=0 && n<=256);
        rows[..n as usize*3].chunks_exact(3).map(|row|row[0]).collect()
    }
    #[test]
    fn composite_graph_rejects_cycles_truncation_and_invalid_references() {
        let mut composite=vec![0xff,0xff,0,0,0,0,0,0,0,0,0,0,0,0,0,0];
        assert!(composite_graph(&composite,&[0,16]).is_none());
        composite[13]=1;
        assert!(composite_graph(&composite,&[0,16]).is_none());
        assert!(composite_graph(&composite[..15],&[0,15]).is_none());
        let mut two=composite.clone(); two.extend_from_slice(&[0;12]);
        assert!(composite_graph(&two,&[0,16,28]).is_some());
    }
    #[test]
    fn dsm_roundtrip_preserves_und_and_explicit_english_languages() {
        let root=tempfile::tempdir().unwrap();
        let source=root.path().join("languages.mkv");
        let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned REDUX_TEST_FFMPEG");
        let ffprobe=std::env::var_os("REDUX_TEST_FFPROBE").expect("pinned REDUX_TEST_FFPROBE");
        let output=Command::new(ffmpeg).args(["-nostdin","-v","error","-f","lavfi","-i","sine=sample_rate=44100:d=0.25",
            "-map","0:a","-map","0:a","-c:a","pcm_s16le","-map_metadata","-1",
            "-metadata:s:a:0","language=und","-metadata:s:a:1","language=eng","-write_crc32","0"])
            .arg(&source).output().unwrap();
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        let dsm=root.path().join("languages.dsm");
        let reverse=root.path().join("reverse.mkv");
        crate::remux_file(&source,&dsm).unwrap();
        crate::remux_file(&dsm,&reverse).unwrap();
        let probe=|path:&Path| {
            let output=Command::new(&ffprobe).args(["-v","error","-select_streams","a",
                "-show_entries","stream_tags=language","-of","compact=p=0:nk=1"])
                .arg(path).output().unwrap();
            assert!(output.status.success());
            String::from_utf8(output.stdout).unwrap()
        };
        let before=probe(&source);
        assert!(before.contains("eng"));
        assert_eq!(probe(&reverse),before);
        let _runtime=crate::BloodThread::enter().unwrap();
        let mut omitted=std::fs::read(&source).unwrap();
        assert_eq!(language_presence(&omitted),vec![1,1]);
        assert_eq!(language_presence(&std::fs::read(&reverse).unwrap()),vec![1,1]);
        // Replace the first explicit und with a same-sized EBML Void. The
        // generated input has CRC writing disabled, and offsets stay unchanged.
        let marker=b"\x22\xb5\x9c\x83und";
        let matches:Vec<_>=omitted.windows(marker.len()).enumerate().filter_map(|(i,w)|(w==marker).then_some(i)).collect();
        assert_eq!(matches.len(),1);
        omitted[matches[0]..matches[0]+7].copy_from_slice(&[0xec,0x85,0,0,0,0,0]);
        assert_eq!(language_presence(&omitted),vec![0,1]);
        let omitted_source=root.path().join("omitted.mkv");
        let omitted_dsm=root.path().join("omitted.dsm");
        let omitted_reverse=root.path().join("omitted-reverse.mkv");
        std::fs::write(&omitted_source,omitted).unwrap();
        crate::remux_file(&omitted_source,&omitted_dsm).unwrap();
        crate::remux_file(&omitted_dsm,&omitted_reverse).unwrap();
        assert_eq!(language_presence(&std::fs::read(&omitted_reverse).unwrap()),vec![0,1]);
        assert_eq!(probe(&omitted_reverse),probe(&omitted_source));
        let mut damaged=std::fs::read(&dsm).unwrap();
        let marker=damaged.windows(6).position(|w|w==b"MLNG1\0").unwrap();
        damaged[marker+4]=b'2';
        let bad=root.path().join("bad-language.dsm");
        let bad_out=root.path().join("bad-language.mkv");
        std::fs::write(&bad,damaged).unwrap();
        assert!(crate::remux_file(&bad,&bad_out).is_err());
        assert!(!bad_out.exists());
    }
    fn attachment(size:usize)->FontAttachment {
        FontAttachment {name:"Geist.ttf".into(),mime:"font/ttf".into(),offset:0,size}
    }
    fn generate(root:&Path,name:&str,mime:&str,bitexact:bool,video:bool)->PathBuf {
        let file=root.join(format!("{name}.mkv"));
        let manifest=std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(||std::env::current_dir().unwrap());
        let font=manifest.join("../../ui-design-system/FontPlan/fonts/Geist/Geist.ttf");
        let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned REDUX_TEST_FFMPEG");
        let mut command=Command::new(ffmpeg);
        command.args(["-nostdin","-v","error","-f","lavfi","-i","sine=sample_rate=44100:d=0.25"]);
        if video {
            command.args(["-f","lavfi","-i","testsrc2=size=32x32:rate=4:duration=0.25","-map","1:v","-map","0:a","-c:v","libx264","-threads:v","1"]);
        } else { command.args(["-map","0:a"]); }
        command.args(["-c:a","pcm_s16le","-map_metadata","-1","-metadata:s:a:0","language=fra","-attach"]).arg(font)
            .args(["-metadata:s:t:0",&format!("mimetype={mime}"),"-metadata:s:t:0","filename=Geist.ttf"]);
        if bitexact { command.args(["-fflags","+bitexact","-flags:a","+bitexact"]); }
        let output=command.arg(&file).output().expect("run pinned FFmpeg");
        assert!(output.status.success(),"{}",String::from_utf8_lossy(&output.stderr));
        file
    }
    // Keep checksums correct so these negatives exercise structural validation.
    fn damage_table(bytes:&[u8],tag:&[u8;4],offset:usize,value:&[u8])->Vec<u8> {
        let mut data=bytes.to_vec();
        let count=usize::from(be16(&data,4).unwrap());
        let record=(0..count).map(|i|12+i*16).find(|&p|&data[p..p+4]==tag).unwrap();
        let start=be32(&data,record+8).unwrap() as usize;
        let len=be32(&data,record+12).unwrap() as usize;
        assert!(offset+value.len()<=len);
        data[start+offset..start+offset+value.len()].copy_from_slice(value);
        let sum=|data:&[u8]| data.chunks_exact(4).fold(0u32,|a,w|a.wrapping_add(u32::from_be_bytes(w.try_into().unwrap())));
        let padded=(len+3)&!3;
        let table_sum=sum(&data[start..start+padded]);
        data[record+4..record+8].copy_from_slice(&table_sum.to_be_bytes());
        let head=(0..count).map(|i|12+i*16).find(|&p|&data[p..p+4]==b"head").unwrap();
        let head_start=be32(&data,head+8).unwrap() as usize;
        data[head_start+8..head_start+12].fill(0);
        let adjustment=0xb1b0afbAu32.wrapping_sub(sum(&data));
        data[head_start+8..head_start+12].copy_from_slice(&adjustment.to_be_bytes());
        data
    }
    #[test]
    fn real_variable_font_copy_is_bounded_and_render_validation_stays_strict() {
        let _runtime=crate::BloodThread::enter().unwrap();
        let bytes=font(); let item=attachment(bytes.len());
        for mime in ["font/ttf","application/x-font-ttf","application/x-truetype-font"] {
            assert!(validate_bytes_for_copy(&bytes,"Geist.ttf",mime),"{mime}");
        }
        assert!(matches!(super::super::FontBatch::read(&bytes,&[item.clone()]),Err(FontError::InvalidFont)));
        let mut bad=bytes.clone(); bad[100]^=1;
        assert!(!validate_bytes_for_copy(&bad,"Geist.ttf","font/ttf"));
        assert!(!validate_bytes_for_copy(&bytes,"../Geist.ttf","font/ttf"));
        assert!(!validate_bytes_for_copy(&bytes,"Geist.ttf","application/pdf"));
        let broken_loca=damage_table(&bytes,b"loca",0,&[0,1]);
        assert!(!validate_bytes_for_copy(&broken_loca,"Geist.ttf","font/ttf"));
        let broken_fvar=damage_table(&bytes,b"fvar",0,&[0,0]);
        assert!(!validate_bytes_for_copy(&broken_fvar,"Geist.ttf","font/ttf"));
        let broken_layout=damage_table(&bytes,b"GPOS",4,&[0xff,0xff]);
        assert!(!validate_bytes_for_copy(&broken_layout,"Geist.ttf","font/ttf"));
        for size in [0,1,11,12,bytes.len()-1] {assert!(!validate_bytes_for_copy(&bytes[..size],"Geist.ttf","font/ttf"));}
        let mut range=item.clone(); range.offset=usize::MAX;
        assert!(matches!(validate_for_copy(&bytes,&[range]),Err(FontError::InvalidRange)));
        assert!(matches!(validate_for_copy(&bytes,&vec![item;17]),Err(FontError::TooMany)));
    }
    #[test]
    fn unsupported_global_and_stream_tags_are_not_dropped_without_fonts() {
        let root=tempfile::tempdir().unwrap();
        let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned REDUX_TEST_FFMPEG");
        for (index,options) in [["-metadata","comment=keep me"],["-metadata:s:a:0","artist=keep me"]].into_iter().enumerate() {
            let source=root.path().join(format!("unsupported-{index}.mkv"));
            let result=Command::new(&ffmpeg).args(["-nostdin","-v","error","-f","lavfi","-i","sine=sample_rate=44100:d=0.25","-c:a","pcm_s16le","-map_metadata","-1"])
                .args(options).arg(&source).output().unwrap();
            assert!(result.status.success(),"{}",String::from_utf8_lossy(&result.stderr));
            let out=root.path().join(format!("unsupported-{index}.dsm"));
            assert!(crate::remux_file(&source,&out).is_err());
            assert!(!out.exists());
        }
    }
    #[test]
    fn original_h264_pcm_font_fixture_shape_preserves_scoped_metadata() {
        let root=tempfile::tempdir().unwrap();
        let source=root.path().join("font – проверка.mkv");
        let ffmpeg=std::env::var_os("REDUX_TEST_FFMPEG").expect("pinned REDUX_TEST_FFMPEG");
        let ffprobe=std::env::var_os("REDUX_TEST_FFPROBE").expect("pinned REDUX_TEST_FFPROBE");
        let manifest=std::env::var_os("CARGO_MANIFEST_DIR").map(PathBuf::from).unwrap_or_else(||std::env::current_dir().unwrap());
        let font_path=manifest.join("../../ui-design-system/FontPlan/fonts/Geist/Geist.ttf");
        let run=Command::new(ffmpeg).args(["-nostdin","-v","error","-f","lavfi","-i","testsrc2=size=96x64:rate=25:duration=1.6", "-f","lavfi","-i","sine=frequency=733:sample_rate=48000:duration=1.6", "-map","0:v","-map","1:a","-map_metadata","-1","-c:v","libx264","-threads","1","-c:a","pcm_s16le","-metadata","title=Media Ω","-metadata:s:a:0","language=fra","-metadata:s:v:0","title=Video","-bf","0","-g","10","-x264-params","threads=1","-attach"]).arg(font_path).args(["-metadata:s:t:0","mimetype=application/x-truetype-font","-metadata:s:t:0","filename=Geist.ttf"]).arg(&source).output().unwrap();
        assert!(run.status.success(),"{}",String::from_utf8_lossy(&run.stderr));
        let dsm=root.path().join("font.dsm"); let reverse=root.path().join("reverse.mkv"); let mkv=root.path().join("same.mkv");
        crate::remux_file(&source,&dsm).unwrap();
        crate::remux_file(&dsm,&reverse).unwrap();
        crate::remux_file(&source,&mkv).unwrap();
        let _runtime=crate::BloodThread::enter().unwrap();
        let input=std::fs::read(&source).unwrap(); let expected=tags(&input);
        let (original,_)=crate::demux_mkv::direct_with_fonts(&input).unwrap();
        for output in [&mkv,&reverse] {
            let bytes=std::fs::read(output).unwrap(); assert_eq!(tags(&bytes),expected);
            let (copy,fonts)=crate::demux_mkv::direct_with_fonts(&bytes).unwrap();
            assert_eq!(copy.streams.len(),original.streams.len());
            for (a,b) in copy.streams.iter().zip(&original.streams) {assert_eq!(a.language,b.language);assert_eq!(a.title,b.title);}
            assert_eq!(fonts.len(),1); assert_eq!(&bytes[fonts[0].offset..fonts[0].offset+fonts[0].size],font());
            let probe=Command::new(&ffprobe).args(["-v","error","-show_entries","format_tags=title:stream_tags=title,language,filename,mimetype","-of","compact"]).arg(output).output().unwrap();
            assert!(probe.status.success()); let text=String::from_utf8(probe.stdout).unwrap();
            for value in ["Media Ω","Video","fra","Geist.ttf","application/x-truetype-font"] {assert!(text.contains(value),"missing {value}: {text}");}
        }
    }
    #[test]
    fn real_variable_font_remux_preserves_bytes_and_rejects_corruption_atomically() {
        let root=tempfile::tempdir().unwrap(); let expected=font();
        for (index,mime) in ["font/ttf","application/x-font-ttf","application/x-truetype-font"].into_iter().enumerate() {
            for bitexact in [false,true] {
                let label=format!("audio-{index}-{bitexact}");
                let source=generate(root.path(),&label,mime,bitexact,false);
                let mkv=root.path().join(format!("{label}-copy.mkv"));
                let dsm=root.path().join(format!("{label}-copy.dsm"));
                let reverse=root.path().join(format!("{label}-reverse.mkv"));
                crate::remux_file(&source,&mkv).unwrap();
                crate::remux_file(&source,&dsm).unwrap();
                crate::remux_file(&dsm,&reverse).unwrap();
                let _runtime=crate::BloodThread::enter().unwrap();
                let source_bytes=std::fs::read(&source).unwrap();
                let expected_tags=tags(&source_bytes);
                assert!(!expected_tags.is_empty());
                let (original,_)=crate::demux_mkv::direct_with_fonts(&source_bytes).unwrap();
                for path in [&mkv,&reverse] {
                    let data=std::fs::read(path).unwrap();
                    assert_eq!(tags(&data),expected_tags,"scoped encoder/duration tags");
                    let (copied,fonts)=crate::demux_mkv::direct_with_fonts(&data).unwrap();
                    assert_eq!(copied.streams.len(),original.streams.len());
                    for (a,b) in copied.streams.iter().zip(&original.streams) {assert_eq!(a.language,b.language);assert_eq!(a.title,b.title);}
                    assert_eq!(copied.index.packets.len(),original.index.packets.len());
                    for (a,b) in copied.index.packets.iter().zip(&original.index.packets) {assert_eq!(a.pts,b.pts);}
                    assert_eq!(fonts.len(),1); assert_eq!(fonts[0].name,"Geist.ttf"); assert_eq!(fonts[0].mime,mime);
                    assert_eq!(&data[fonts[0].offset..fonts[0].offset+fonts[0].size],expected);
                }
                let data=std::fs::read(&dsm).unwrap();
                assert!(crate::demux_dsm::font_attachments(&data).is_none());
                let fonts=crate::demux_dsm::font_attachments_for_copy(&data).unwrap();
                assert_eq!(fonts.len(),1); assert_eq!(fonts[0].data,expected);
                if index==0 && !bitexact {
                    let ffprobe=std::env::var_os("REDUX_TEST_FFPROBE").expect("pinned REDUX_TEST_FFPROBE");
                    let probe=Command::new(ffprobe).args(["-v","error","-show_entries","stream_tags=filename,mimetype,ENCODER,DURATION","-of","compact"]).arg(&reverse).output().unwrap();
                    assert!(probe.status.success());
                    let text=String::from_utf8(probe.stdout).unwrap();
                    assert!(text.contains("Geist.ttf") && text.contains(mime) && text.contains("ENCODER") && text.contains("DURATION"),"{text}");
                    let marker=data.windows(4).position(|w|w==b"mk1:").unwrap();
                    let mut invalid_tag=data.clone(); invalid_tag[marker+2]=b'2';
                    let invalid_tag_file=root.path().join("damaged-tag.dsm"); std::fs::write(&invalid_tag_file,invalid_tag).unwrap();
                    let invalid_tag_out=root.path().join("damaged-tag.mkv");
                    assert!(crate::remux_file(&invalid_tag_file,&invalid_tag_out).is_err()); assert!(!invalid_tag_out.exists());
                    let mut invalid=data.clone(); invalid[fonts[0].offset+100]^=1;
                    let bad=root.path().join("damaged.dsm"); std::fs::write(&bad,invalid).unwrap();
                    for ext in ["mkv","dsm"] {
                        let out=root.path().join(format!("damaged-dsm-out.{ext}"));
                        assert!(crate::remux_file(&bad,&out).is_err()); assert!(!out.exists());
                    }
                }
            }
        }
        let source=generate(root.path(),"video","font/ttf",false,true);
        {
            let _runtime=crate::BloodThread::enter().unwrap();
            let bytes=std::fs::read(&source).unwrap();
            let (direct,_)=crate::demux_mkv::direct_with_fonts(&bytes).unwrap();
            let video=direct.index.packets.iter().find(|p|direct.streams[p.stream as usize].kind==1).unwrap();
            assert_eq!(video.dts,crate::splitter_api::UNKNOWN);
        }
        let ffprobe=std::env::var_os("REDUX_TEST_FFPROBE").expect("pinned REDUX_TEST_FFPROBE");
        let timing=Command::new(ffprobe).args(["-v","error","-select_streams","v:0","-show_entries","packet=dts_time","-of","compact"]).arg(&source).output().unwrap();
        assert!(timing.status.success() && String::from_utf8_lossy(&timing.stdout).contains("dts_time=N/A"));
        for ext in ["mkv","dsm"] {
            crate::remux_file(&source,&root.path().join(format!("video-out.{ext}"))).unwrap();
        }
        let mut unknown=std::fs::read(&source).unwrap();
        let name=unknown.windows(7).position(|w|w==b"ENCODER").unwrap();
        unknown[name..name+7].copy_from_slice(b"UNKNOWN");
        let mixed=root.path().join("mixed-tags.mkv"); std::fs::write(&mixed,unknown).unwrap();
        let mixed_out=root.path().join("mixed-tags.dsm");
        assert!(crate::remux_file(&mixed,&mixed_out).is_err()); assert!(!mixed_out.exists());
        let mut damaged=std::fs::read(&source).unwrap();
        let offset=damaged.windows(expected.len()).position(|w|w==expected).unwrap();
        damaged[offset+100]^=1;
        let bad=root.path().join("damaged.mkv"); std::fs::write(&bad,damaged).unwrap();
        for ext in ["mkv","dsm"] {
            let out=root.path().join(format!("damaged-out.{ext}"));
            assert!(crate::remux_file(&bad,&out).is_err()); assert!(!out.exists());
        }
    }
}
