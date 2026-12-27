#include "stdafx.h"
#include "BaseGraph.h"
#include <iterator>
#include <mutex>

namespace {
struct PinReport {
    std::wstring name;
    std::wstring text;
    size_t types;
};

std::mutex reportsLock;
std::vector<PinReport> pendingReports;
}

// OpenFile and OpenDVD may run on CGraphThread. Finish all graph access and
// release every CMediaType on that thread, even when opening the file fails.
void canopy_graph_report(IGraphBuilderDeadEnd* graph)
{
    try {
        std::vector<PinReport> pins;
        std::list<CStringW> path;
        std::list<CMediaType> types;
        for (int i = 0; graph->GetDeadEnd(i, path, types) == S_OK; ++i) {
            if (path.empty()) continue;
            PinReport pin{path.back().GetString(), {}, types.size()};
            for (const auto& step : path) {
                pin.text.append(step.GetString()).append(L"\n");
            }
            pin.text += L"\n";
            size_t index = 0;
            for (const auto& type : types) {
                pin.text += L"Media Type " + std::to_wstring(index++) + L":\n--------------------------\n";
                std::list<CString> lines;
                CMediaTypeEx(type).Dump(lines);
                for (const auto& line : lines) {
                    pin.text.append(line.GetString()).append(L"\n");
                }
                pin.text += L"\n";
            }
            pins.push_back(std::move(pin));
        }
        std::lock_guard<std::mutex> guard(reportsLock);
        pendingReports.insert(pendingReports.end(),
            std::make_move_iterator(pins.begin()), std::make_move_iterator(pins.end()));
    } catch (CException* error) {
        error->Delete();
        DLog(L"Could not collect failed pin diagnostics.");
    } catch (...) {
        // A diagnostic must not change the result of opening the media.
        DLog(L"Could not collect failed pin diagnostics.");
    }
}

// Drain on the GPUI thread. Neither the graph nor the queue is locked during
// the synchronous callbacks, and no message or raw pointer outlives shutdown.
extern "C" void mpc_take_graph_reports(void* ctx,
    void (*visit)(void*, const wchar_t*, const wchar_t*, size_t))
{
    std::vector<PinReport> pins;
    {
        std::lock_guard<std::mutex> guard(reportsLock);
        pendingReports.swap(pins);
    }
    for (const auto& pin : pins) {
        visit(ctx, pin.name.c_str(), pin.text.c_str(), pin.types);
    }
}
