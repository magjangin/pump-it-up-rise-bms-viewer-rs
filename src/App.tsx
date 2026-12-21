import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { open, save } from "@tauri-apps/plugin-dialog";
import {
  Check,
  Copy,
  Download,
  FileCode2,
  FolderOpen,
  Image as ImageIcon,
  Loader2,
  Music,
  Package,
  RefreshCw,
  Save,
  Search,
} from "lucide-react";
import type {
  ChartDetailResponse,
  ExportBatchResult,
  ExportOptions,
  ScanResponse,
  SongDetailResponse,
  SongEntry,
} from "./types";

type ActiveTab = "bms" | "raw" | "export";
type ModeFilter = "ALL" | "Single" | "HalfDouble" | "Double";

const textEncoder = new TextEncoder();

function modeShortLabel(mode: string): string {
  if (mode === "Single") return "S";
  if (mode === "HalfDouble") return "HD";
  if (mode === "Double") return "D";
  return mode;
}

function modeBadgeClass(mode: string): string {
  if (mode === "Single") return "badge badge-single";
  if (mode === "HalfDouble") return "badge badge-halfdouble";
  if (mode === "Double") return "badge badge-double";
  return "badge badge-muted";
}

export default function App() {
  const [gameRoot, setGameRoot] = useState("");
  const [scanInfo, setScanInfo] = useState<ScanResponse | null>(null);
  const [scanning, setScanning] = useState(false);

  const [searchQuery, setSearchQuery] = useState("");
  const [modeFilter, setModeFilter] = useState<ModeFilter>("ALL");

  const [selectedSongId, setSelectedSongId] = useState<string | null>(null);
  const [checkedIds, setCheckedIds] = useState<Set<string>>(new Set());

  const [coverUrl, setCoverUrl] = useState<string | null>(null);
  const [loadingCover, setLoadingCover] = useState(false);

  const [selectedChartName, setSelectedChartName] = useState<string | null>(null);
  const [chartDetail, setChartDetail] = useState<ChartDetailResponse | null>(null);
  const [chartError, setChartError] = useState<string | null>(null);
  const [savingBms, setSavingBms] = useState(false);
  const [loadingChart, setLoadingChart] = useState(false);

  const [activeTab, setActiveTab] = useState<ActiveTab>("bms");
  const [copied, setCopied] = useState(false);

  const [exportOptions, setExportOptions] = useState<ExportOptions>({
    includeBms: true,
    includeAudio: true,
    includeCover: true,
  });
  const [exporting, setExporting] = useState(false);
  const [exportResult, setExportResult] = useState<ExportBatchResult | null>(null);

  const [statusText, setStatusText] = useState("초기화 중...");
  const scanReqIdRef = useRef(0);
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const runScan = useCallback(async (targetPath?: string) => {
    const reqId = ++scanReqIdRef.current;
    setScanning(true);
    setStatusText("게임 폴더 병렬 스캔 중...");
    try {
      const res = await invoke<ScanResponse>("scan_library", {
        path: targetPath ?? null,
      });
      if (reqId !== scanReqIdRef.current) return;
      setScanInfo(res);
      setGameRoot(res.gameRoot);
      setCheckedIds(new Set());
      setChartError(null);
      setSelectedChartName(null);
      setSelectedSongId(res.songs.length > 0 ? res.songs[0].id : null);
      setStatusText(
        `스캔 완료: ${res.totalSongs}곡 / ${res.totalCharts}개 차트 (${res.durationMs} ms)`
      );
    } catch (err) {
      if (reqId !== scanReqIdRef.current) return;
      setStatusText(`스캔 실패: ${String(err)}`);
    } finally {
      if (reqId === scanReqIdRef.current) {
        setScanning(false);
      }
    }
  }, []);

  useEffect(() => {
    let active = true;
    invoke<string>("get_default_game_path")
      .then((defPath) => {
        if (!active) return;
        setGameRoot(defPath);
        return runScan(defPath);
      })
      .catch((err) => {
        if (active) setStatusText(`기본 경로 조회 실패: ${String(err)}`);
      });
    return () => {
      active = false;
    };
  }, [runScan]);

  const filteredSongs = useMemo(() => {
    const all = scanInfo?.songs ?? [];
    const q = searchQuery.trim().toLowerCase();
    return all.filter((s) => {
      if (modeFilter !== "ALL" && !s.modes.includes(modeFilter)) {
        return false;
      }
      if (!q) return true;
      return (
        s.id.toLowerCase().includes(q) ||
        s.title.toLowerCase().includes(q) ||
        s.charts.some((c) => c.name.toLowerCase().includes(q))
      );
    });
  }, [scanInfo, searchQuery, modeFilter]);

  const selectedSong: SongEntry | null = useMemo(() => {
    if (!selectedSongId || !scanInfo) return null;
    return scanInfo.songs.find((s) => s.id === selectedSongId) ?? null;
  }, [selectedSongId, scanInfo]);

  const effectiveChartName = useMemo(() => {
    if (!selectedSong) return null;
    if (selectedChartName && selectedSong.charts.some((c) => c.name === selectedChartName)) {
      return selectedChartName;
    }
    return selectedSong.charts[0]?.name ?? null;
  }, [selectedSong, selectedChartName]);

  const bmsByteLength = useMemo(() => {
    if (!chartDetail) return 0;
    return textEncoder.encode(chartDetail.bmsText).length;
  }, [chartDetail]);

  // 곡 변경 시 커버 로드
  useEffect(() => {
    if (!selectedSong) {
      setCoverUrl(null);
      setChartDetail(null);
      setChartError(null);
      setLoadingCover(false);
      return;
    }

    let cancelled = false;
    setCoverUrl(null);
    setChartDetail(null);
    setChartError(null);

    if (selectedSong.hasCover) {
      setLoadingCover(true);
      invoke<SongDetailResponse>("load_song_cover", { songId: selectedSong.id })
        .then((res) => {
          if (!cancelled) setCoverUrl(res.coverDataUrl);
        })
        .catch(() => {
          if (!cancelled) setCoverUrl(null);
        })
        .finally(() => {
          if (!cancelled) setLoadingCover(false);
        });
    } else {
      setLoadingCover(false);
    }

    return () => {
      cancelled = true;
    };
  }, [selectedSong]);

  // 차트 변경 시 복호화 + NX20 + BMS 변환
  useEffect(() => {
    if (!selectedSong || !effectiveChartName) {
      setChartDetail(null);
      setLoadingChart(false);
      return;
    }

    let cancelled = false;
    setLoadingChart(true);
    setChartError(null);
    setStatusText(`${selectedSong.id} / ${effectiveChartName} 복호화 및 BMS 변환 중...`);

    invoke<ChartDetailResponse>("load_chart_detail", {
      songId: selectedSong.id,
      chartName: effectiveChartName,
    })
      .then((res) => {
        if (cancelled) return;
        setChartDetail(res);
        setStatusText(
          `로드 완료: ${res.songId} [${res.chartName}] — 노트 ${res.noteCount}개 (${res.loadMs} ms)`
        );
      })
      .catch((err) => {
        if (!cancelled) {
          setChartDetail(null);
          setChartError(String(err));
          setStatusText(`차트 파싱 실패: ${String(err)}`);
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingChart(false);
      });

    return () => {
      cancelled = true;
    };
  }, [selectedSong, effectiveChartName]);

  const handleBrowseFolder = async () => {
    try {
      const picked = await open({
        directory: true,
        multiple: false,
        title: "PUMP IT UP RISE 게임 폴더 선택",
        defaultPath: gameRoot || undefined,
      });
      if (typeof picked === "string" && picked.trim()) {
        setGameRoot(picked);
        await runScan(picked);
      }
    } catch (err) {
      setStatusText(`폴더 선택 실패: ${String(err)}`);
    }
  };

  const toggleCheck = (id: string) => {
    setCheckedIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  const selectAllFiltered = () => {
    setCheckedIds(new Set(filteredSongs.map((s) => s.id)));
  };

  const clearChecked = () => {
    setCheckedIds(new Set());
  };

  const handleCopyBms = async () => {
    if (!chartDetail?.bmsText) return;
    try {
      await navigator.clipboard.writeText(chartDetail.bmsText);
      setCopied(true);
      setStatusText("BMS 텍스트를 클립보드에 복사했습니다.");
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopied(false);
        copyTimerRef.current = null;
      }, 1500);
    } catch (err) {
      setStatusText(`클립보드 복사 실패: ${String(err)}`);
    }
  };

  const handleSaveBms = async () => {
    if (!chartDetail || savingBms) return;
    setSavingBms(true);
    try {
      const outPath = await save({
        title: "BMS 파일 저장",
        defaultPath: `${chartDetail.songId}_${chartDetail.chartName}.bms`,
        filters: [{ name: "BMS Chart", extensions: ["bms"] }],
      });
      if (!outPath) return;
      const bytes = await invoke<number>("save_text_file", {
        path: outPath,
        content: chartDetail.bmsText,
      });
      setStatusText(`BMS 저장 완료: ${outPath} (${bytes.toLocaleString()} B)`);
    } catch (err) {
      setStatusText(`BMS 저장 실패: ${String(err)}`);
    } finally {
      setSavingBms(false);
    }
  };

  const runBatchExport = async (targetIds: string[]) => {
    if (exporting) return;
    if (targetIds.length === 0) {
      setStatusText("추출할 곡을 1개 이상 선택하세요.");
      return;
    }
    let pickedDir: string | string[] | null;
    try {
      pickedDir = await open({
        directory: true,
        multiple: false,
        title: "추출할 상위 폴더 선택",
      });
    } catch (err) {
      setStatusText(`출력 폴더 선택 실패: ${String(err)}`);
      return;
    }
    if (typeof pickedDir !== "string" || !pickedDir.trim()) return;

    setExporting(true);
    setActiveTab("export");
    setStatusText(`${targetIds.length}곡 병렬 추출 중...`);
    try {
      const res = await invoke<ExportBatchResult>("export_songs", {
        songIds: targetIds,
        outputDir: pickedDir,
        options: exportOptions,
      });
      setExportResult(res);
      setStatusText(
        `추출 완료: 성공 ${res.succeeded}/${res.totalSongs}곡 (BMS ${res.totalBms}, 음원 ${res.totalAudio}, 커버 ${res.totalCover}) — ${res.durationMs} ms`
      );
    } catch (err) {
      setStatusText(`추출 실패: ${String(err)}`);
    } finally {
      setExporting(false);
    }
  };

  const handleOpenFolder = async (path: string) => {
    try {
      await invoke("open_folder", { path });
    } catch (err) {
      setStatusText(`폴더 열기 실패: ${String(err)}`);
    }
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <FileCode2 size={18} color="#f97316" />
          <span className="brand-title">PIU Rise BMS Viewer RS</span>
          <span className="brand-pill">Rust + Tauri v2</span>
        </div>

        <div className="path-bar">
          <input
            className="text-input"
            value={gameRoot}
            onChange={(e) => setGameRoot(e.target.value)}
            placeholder="PUMP IT UP RISE 게임 루트 폴더 경로"
            onKeyDown={(e) => {
              if (e.key === "Enter" && !scanning) runScan(gameRoot);
            }}
          />
          <button className="btn" onClick={handleBrowseFolder} disabled={scanning}>
            <FolderOpen size={14} />
            폴더 선택
          </button>
          <button
            className="btn btn-primary"
            onClick={() => runScan(gameRoot)}
            disabled={scanning}
          >
            <RefreshCw size={14} className={scanning ? "spin" : ""} />
            스캔
          </button>
        </div>
      </header>

      <main className="workspace">
        <section className="left-pane">
          <div className="left-controls">
            <div className="search-row">
              <div className="search-box">
                <Search size={14} color="#8b9bb4" />
                <input
                  value={searchQuery}
                  onChange={(e) => setSearchQuery(e.target.value)}
                  placeholder="곡 ID, 차트명 검색 (예: 10001, Double_20)..."
                />
              </div>
            </div>

            <div className="cat-pills">
              {(["ALL", "Single", "HalfDouble", "Double"] as ModeFilter[]).map((m) => (
                <button
                  key={m}
                  className={`pill ${modeFilter === m ? "active" : ""}`}
                  onClick={() => setModeFilter(m)}
                >
                  {m === "ALL" ? "전체 모드" : m}
                </button>
              ))}
            </div>

            <div className="bulk-row">
              <span>
                표시 {filteredSongs.length}곡 · 선택{" "}
                <strong style={{ color: "#e6edf7" }}>{checkedIds.size}</strong>곡
              </span>
              <div className="bulk-actions">
                <button className="link-btn" onClick={selectAllFiltered}>
                  전체 선택
                </button>
                <button className="link-btn" onClick={clearChecked}>
                  해제
                </button>
                <button
                  className="btn btn-sky"
                  style={{ padding: "4px 9px", fontSize: 11 }}
                  disabled={checkedIds.size === 0 || exporting}
                  onClick={() => runBatchExport(Array.from(checkedIds))}
                >
                  <Download size={12} />
                  일괄 추출 ({checkedIds.size})
                </button>
              </div>
            </div>
          </div>

          <div className="song-list">
            {filteredSongs.map((song) => {
              const isSelected = song.id === selectedSongId;
              const isChecked = checkedIds.has(song.id);
              return (
                <div
                  key={song.id}
                  className={`song-row ${isSelected ? "selected" : ""}`}
                  onClick={() => {
                    if (song.id !== selectedSongId) {
                      setSelectedChartName(null);
                      setSelectedSongId(song.id);
                    }
                  }}
                >
                  <input
                    type="checkbox"
                    checked={isChecked}
                    onClick={(e) => e.stopPropagation()}
                    onChange={() => toggleCheck(song.id)}
                  />
                  <div style={{ minWidth: 0 }}>
                    <div className="song-title">{song.title}</div>
                    <div className="song-meta">
                      <span>ID: {song.id}</span>
                      <span>· {song.charts.length}개 차트</span>
                      {song.hasAudio && <Music size={11} color="#38bdf8" />}
                      {song.hasCover && <ImageIcon size={11} color="#34d399" />}
                    </div>
                  </div>
                  <div style={{ display: "flex", gap: 3 }}>
                    {song.modes.map((m) => (
                      <span key={m} className={modeBadgeClass(m)}>
                        {modeShortLabel(m)}
                      </span>
                    ))}
                  </div>
                </div>
              );
            })}
            {filteredSongs.length === 0 && (
              <div className="empty-state" style={{ padding: 32 }}>
                <span>{scanning ? "스캔 중..." : "표시할 곡이 없습니다."}</span>
              </div>
            )}
          </div>
        </section>

        <section className="right-pane">
          <div className="detail-header">
            <div className="cover-box">
              {loadingCover ? (
                <Loader2 size={20} className="spin" />
              ) : coverUrl ? (
                <img src={coverUrl} alt={selectedSong?.title ?? "cover"} />
              ) : (
                <span>No Cover</span>
              )}
            </div>

            <div className="header-info">
              <div className="header-title">
                {selectedSong ? selectedSong.title : "곡을 선택하세요"}
              </div>
              {selectedSong && (
                <div className="header-badges">
                  <span className="badge badge-muted">ID {selectedSong.id}</span>
                  <span className="badge badge-sky">{selectedSong.charts.length}개 차트</span>
                  <span className={`badge ${selectedSong.hasAudio ? "badge-double" : "badge-muted"}`}>
                    음원 {selectedSong.hasAudio ? "있음" : "없음"}
                  </span>
                  <span className={`badge ${selectedSong.hasCover ? "badge-double" : "badge-muted"}`}>
                    커버 {selectedSong.hasCover ? "있음" : "없음"}
                  </span>
                </div>
              )}
            </div>

            <div>
              <button
                className="btn btn-primary"
                disabled={!selectedSong || exporting}
                onClick={() => selectedSong && runBatchExport([selectedSong.id])}
              >
                <Package size={14} />
                현재 곡 패키지 추출
              </button>
            </div>
          </div>

          <div className="tab-bar">
            <div className="tabs">
              <button
                className={`tab-btn ${activeTab === "bms" ? "active" : ""}`}
                onClick={() => setActiveTab("bms")}
              >
                BMS 뷰어
              </button>
              <button
                className={`tab-btn ${activeTab === "raw" ? "active" : ""}`}
                onClick={() => setActiveTab("raw")}
              >
                NX20 원문
              </button>
              <button
                className={`tab-btn ${activeTab === "export" ? "active" : ""}`}
                onClick={() => setActiveTab("export")}
              >
                일괄 추출 / 결과
              </button>
            </div>

            {activeTab === "bms" && chartDetail && (
              <div style={{ display: "flex", gap: 6, padding: "4px 0" }}>
                <button className="btn" onClick={handleCopyBms}>
                  {copied ? <Check size={13} color="#34d399" /> : <Copy size={13} />}
                  {copied ? "복사됨" : "BMS 복사"}
                </button>
                <button
                  className="btn btn-sky"
                  onClick={handleSaveBms}
                  disabled={exporting || savingBms}
                >
                  <Save size={13} />
                  .bms 저장
                </button>
              </div>
            )}
          </div>

          {activeTab === "bms" && (
            <div className="tab-body">
              {selectedSong ? (
                <>
                  <div className="chart-bar">
                    <div className="chart-chips">
                      {selectedSong.charts.map((slot) => {
                        const isActive = slot.name === effectiveChartName;
                        return (
                          <button
                            key={slot.name}
                            className={`chart-chip ${isActive ? `active-${slot.mode}` : ""}`}
                            onClick={() => setSelectedChartName(slot.name)}
                          >
                            {modeShortLabel(slot.mode)}
                            {slot.level}
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  {loadingChart ? (
                    <div className="empty-state">
                      <Loader2 size={22} className="spin" />
                      <span>NX20 복호화 및 BMS 변환 중...</span>
                    </div>
                  ) : chartDetail ? (
                    <>
                      <div className="meta-strip">
                        <span>
                          차트 <strong>{chartDetail.chartName}</strong> ·{" "}
                          <strong>{chartDetail.laneCount}키</strong> · BPM{" "}
                          <strong>{chartDetail.initialBpm.toFixed(2)}</strong>
                          {chartDetail.bpmEventCount > 1 &&
                            ` (변속 ${chartDetail.bpmEventCount - 1}회)`}
                        </span>
                        <span>
                          노트 <strong>{chartDetail.noteCount.toLocaleString()}</strong> (탭{" "}
                          {chartDetail.tapCount.toLocaleString()} / 롱{" "}
                          {chartDetail.holdCount.toLocaleString()}) · 길이{" "}
                          <strong>{chartDetail.durationSec.toFixed(1)}초</strong> ·{" "}
                          {bmsByteLength.toLocaleString()} B ({chartDetail.loadMs} ms)
                        </span>
                      </div>
                      {chartDetail.bmsWarnings.length > 0 && (
                        <div className="notice-box">{chartDetail.bmsWarnings.join("\n")}</div>
                      )}
                      <pre className="bms-viewer">{chartDetail.bmsText}</pre>
                    </>
                  ) : chartError ? (
                    <div className="notice-box notice-error">
                      {effectiveChartName} 차트를 읽지 못했습니다: {chartError}
                    </div>
                  ) : (
                    <div className="empty-state">차트를 선택하세요.</div>
                  )}
                </>
              ) : (
                <div className="empty-state">좌측 목록에서 곡을 선택하세요.</div>
              )}
            </div>
          )}

          {activeTab === "raw" && (
            <div className="tab-body">
              {loadingChart ? (
                <div className="empty-state">
                  <Loader2 size={22} className="spin" />
                  <span>NX20 원문 로드 중...</span>
                </div>
              ) : chartDetail ? (
                <pre className="bms-viewer">{chartDetail.rawPreviewText}</pre>
              ) : chartError ? (
                <div className="notice-box notice-error">
                  {effectiveChartName} 차트를 읽지 못했습니다: {chartError}
                </div>
              ) : (
                <div className="empty-state">선택된 차트가 없습니다.</div>
              )}
            </div>
          )}

          {activeTab === "export" && (
            <div className="tab-body">
              <div className="settings-card">
                <div style={{ fontWeight: 700, fontSize: 13 }}>일괄 추출 옵션</div>
                <div className="check-grid">
                  <label className="check-label">
                    <input
                      type="checkbox"
                      checked={exportOptions.includeBms}
                      onChange={(e) =>
                        setExportOptions((o) => ({ ...o, includeBms: e.target.checked }))
                      }
                    />
                    <span>모든 난이도 BMS (.bms)</span>
                  </label>
                  <label className="check-label">
                    <input
                      type="checkbox"
                      checked={exportOptions.includeAudio}
                      onChange={(e) =>
                        setExportOptions((o) => ({ ...o, includeAudio: e.target.checked }))
                      }
                    />
                    <span>복호화 음원 (music.mp3 / ogg / wav)</span>
                  </label>
                  <label className="check-label">
                    <input
                      type="checkbox"
                      checked={exportOptions.includeCover}
                      onChange={(e) =>
                        setExportOptions((o) => ({ ...o, includeCover: e.target.checked }))
                      }
                    />
                    <span>커버 이미지 (cover.png)</span>
                  </label>
                </div>

                <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
                  <button
                    className="btn btn-primary"
                    disabled={checkedIds.size === 0 || exporting}
                    onClick={() => runBatchExport(Array.from(checkedIds))}
                  >
                    {exporting ? (
                      <Loader2 size={14} className="spin" />
                    ) : (
                      <Download size={14} />
                    )}
                    체크된 {checkedIds.size}곡 일괄 추출
                  </button>
                  {selectedSong && (
                    <button
                      className="btn"
                      disabled={exporting}
                      onClick={() => runBatchExport([selectedSong.id])}
                    >
                      현재 곡({selectedSong.id})만 추출
                    </button>
                  )}
                </div>
              </div>

              {exportResult && (
                <div className="settings-card">
                  <div
                    style={{
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      gap: 8,
                    }}
                  >
                    <div>
                      <strong>추출 결과:</strong> 성공 {exportResult.succeeded} / 실패{" "}
                      {exportResult.failed} (총 {exportResult.totalSongs}곡) · BMS{" "}
                      {exportResult.totalBms}개 · 음원 {exportResult.totalAudio}개 · 커버{" "}
                      {exportResult.totalCover}개 · {exportResult.durationMs} ms
                    </div>
                    <button
                      className="btn btn-sky"
                      onClick={() => handleOpenFolder(exportResult.outputDir)}
                    >
                      <FolderOpen size={13} />
                      출력 폴더 열기
                    </button>
                  </div>

                  <div style={{ maxHeight: 340, overflow: "auto" }}>
                    <table className="result-table">
                      <thead>
                        <tr>
                          <th>곡 ID</th>
                          <th>BMS</th>
                          <th>음원</th>
                          <th>커버</th>
                          <th>상태</th>
                        </tr>
                      </thead>
                      <tbody>
                        {exportResult.results.map((r, idx) => (
                          <tr key={`${r.songId}-${idx}`}>
                            <td>{r.songId}</td>
                            <td>{r.bmsSaved}개</td>
                            <td>{r.audioSaved ? "O" : "-"}</td>
                            <td>{r.coverSaved ? "O" : "-"}</td>
                            <td
                              style={{
                                color: r.error
                                  ? "#fb7185"
                                  : r.warnings.length > 0
                                    ? "#fbbf24"
                                    : "#34d399",
                              }}
                            >
                              {r.error ??
                                (r.warnings.length > 0
                                  ? `성공 (경고: ${r.warnings.join("; ")})`
                                  : "성공")}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </div>
              )}
            </div>
          )}
        </section>
      </main>

      <footer className="statusbar">
        <span>{statusText}</span>
        <span>
          {scanInfo
            ? `${scanInfo.totalSongs}곡 · ${scanInfo.totalCharts}개 차트 · 스캔 ${scanInfo.durationMs} ms`
            : "대기 중"}
        </span>
      </footer>
    </div>
  );
}
