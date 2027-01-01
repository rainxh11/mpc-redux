#include <windows.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <cstdio>
#include <vector>
#include <array>
#include <algorithm>
#include <cstring>
#include <cmath>
using Microsoft::WRL::ComPtr;
#define TRY(x) do {HRESULT hr_=(x);if(FAILED(hr_)){std::fprintf(stderr,"line %d %08lx\n",__LINE__,(unsigned long)hr_);return 2;}}while(0)
int wmain(int argc, wchar_t** argv) {
 if(argc!=4)return 1;
 std::vector<std::array<float,4>> src;
 int y,u,v;
 while(scanf_s("%d %d %d",&y,&u,&v)==3){
  const double a=(y-64.0)/876.0,b=(u-512.0)/896.0,c=(v-512.0)/896.0;
  src.push_back({float(a+1.5748*c),float(a-0.187324*b-0.468124*c),float(a+1.8556*b),1.f});
 }
 if(!src.size()||src.size()>4096)return 1;
 UINT n=(UINT)src.size();
 ComPtr<ID3D11Device>d;ComPtr<ID3D11DeviceContext>ctx;
 TRY(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_WARP,nullptr,0,nullptr,0,D3D11_SDK_VERSION,&d,nullptr,&ctx));
 ComPtr<ID3DBlob>vsb,psb,err;
 const char* code=R"(struct O{float4 p:SV_POSITION; float2 uv:TEXCOORD;};O main(uint id:SV_VertexID){O v;v.uv=float2((id<<1)&2,id&2);v.p=float4(v.uv*float2(2,-2)+float2(-1,1),0,1);return v;})";
 TRY(D3DCompile(code,strlen(code),nullptr,nullptr,nullptr,"main","vs_5_0",0,0,&vsb,&err));
 auto hr=D3DCompileFromFile(argv[1],nullptr,D3D_COMPILE_STANDARD_FILE_INCLUDE,"main","ps_5_0",D3DCOMPILE_ENABLE_STRICTNESS,0,&psb,&err);
 if(err)std::fwrite(err->GetBufferPointer(),1,err->GetBufferSize(),stderr);
 TRY(hr);
 ComPtr<ID3D11VertexShader>vs; ComPtr<ID3D11PixelShader>ps;
 TRY(d->CreateVertexShader(vsb->GetBufferPointer(),vsb->GetBufferSize(),nullptr,&vs));
 TRY(d->CreatePixelShader(psb->GetBufferPointer(),psb->GetBufferSize(),nullptr,&ps));
 D3D11_TEXTURE2D_DESC td{};td.Width=n;td.Height=1;td.MipLevels=1;td.ArraySize=1;td.Format=DXGI_FORMAT_R32G32B32A32_FLOAT;td.SampleDesc.Count=1;td.Usage=D3D11_USAGE_DEFAULT;td.BindFlags=D3D11_BIND_SHADER_RESOURCE;
 ComPtr<ID3D11Texture2D>in,out,read;
 D3D11_SUBRESOURCE_DATA pixels{src.data(),UINT(n*16),0};
 TRY(d->CreateTexture2D(&td,&pixels,&in));
 td.BindFlags=D3D11_BIND_RENDER_TARGET;TRY(d->CreateTexture2D(&td,nullptr,&out));
 td.BindFlags=0;td.Usage=D3D11_USAGE_STAGING;td.CPUAccessFlags=D3D11_CPU_ACCESS_READ;TRY(d->CreateTexture2D(&td,nullptr,&read));
 ComPtr<ID3D11ShaderResourceView>sv;ComPtr<ID3D11RenderTargetView>rv;
 TRY(d->CreateShaderResourceView(in.Get(),nullptr,&sv));TRY(d->CreateRenderTargetView(out.Get(),nullptr,&rv));
 D3D11_SAMPLER_DESC sd{};sd.Filter=D3D11_FILTER_MIN_MAG_MIP_POINT;sd.AddressU=sd.AddressV=sd.AddressW=D3D11_TEXTURE_ADDRESS_CLAMP;sd.ComparisonFunc=D3D11_COMPARISON_NEVER;sd.MaxLOD=1;
 ComPtr<ID3D11SamplerState>samp;TRY(d->CreateSamplerState(&sd,&samp));
 D3D11_BUFFER_DESC bd{};bd.ByteWidth=16;bd.Usage=D3D11_USAGE_IMMUTABLE;bd.BindFlags=D3D11_BIND_CONSTANT_BUFFER;
 float params[4]={float(10000./_wtof(argv[2])),float(_wtof(argv[3])),0.f,0.f};
 D3D11_SUBRESOURCE_DATA buf{params,0,0};ComPtr<ID3D11Buffer>cb;TRY(d->CreateBuffer(&bd,&buf,&cb));
 D3D11_VIEWPORT vp{0.f,0.f,float(n),1.f,0.f,1.f};ctx->RSSetViewports(1,&vp);
 ctx->OMSetRenderTargets(1,rv.GetAddressOf(),nullptr);ctx->VSSetShader(vs.Get(),nullptr,0);ctx->PSSetShader(ps.Get(),nullptr,0);
 ctx->PSSetShaderResources(0,1,sv.GetAddressOf());ctx->PSSetSamplers(0,1,samp.GetAddressOf());ctx->PSSetConstantBuffers(0,1,cb.GetAddressOf());
 ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);ctx->Draw(3,0);
 ctx->CopyResource(read.Get(),out.Get());D3D11_MAPPED_SUBRESOURCE m{};TRY(ctx->Map(read.Get(),0,D3D11_MAP_READ,0,&m));
 float* result=(float*)m.pData;
 for(unsigned i=0;i<n;i++){for(unsigned j=0;j<3;j++){float f=result[4*i+j];if(!std::isfinite(f))return 3;printf("%d%c",int(std::lround(f*255)),j==2?'\n':' ');}}
 ctx->Unmap(read.Get(),0);
 return 0;
}
