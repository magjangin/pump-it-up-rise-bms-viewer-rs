import type { ListRow } from "./SongRow";

export interface ChartSlot {
  name: string;
  mode: string;
  level: number;
  encryptedStepPath: string;
}

export interface SongEntry {
  id: string;
  title: string;
  dataAssetsDir: string;
  charts: ChartSlot[];
  coverBundlePath: string | null;
  audioFilePath: string | null;
  hasCover: boolean;
  hasAudio: boolean;
  modes: string[];
  row: ListRow;
}

export interface ScanResponse {
  gameRoot: string;
  totalSongs: number;
  totalCharts: number;
  durationMs: number;
  songs: SongEntry[];
}

export interface SongDetailResponse {
  songId: string;
  coverDataUrl: string | null;
  loadMs: number;
}

export interface ChartDetailResponse {
  songId: string;
  chartName: string;
  mode: string;
  level: number;
  laneCount: number;
  initialBpm: number;
  durationSec: number;
  noteCount: number;
  tapCount: number;
  holdCount: number;
  bpmEventCount: number;
  bmsText: string;
  rawPreviewText: string;
  /** BMS 변환 중 생긴 경고 (겹친 이벤트 병합, BPM 테이블 초과, division 사이 싱크 어긋남) */
  bmsWarnings: string[];
  loadMs: number;
}

export interface ExportOptions {
  includeBms: boolean;
  includeAudio: boolean;
  includeCover: boolean;
}

export interface SongExportResult {
  songId: string;
  outputDir: string;
  bmsSaved: number;
  audioSaved: boolean;
  coverSaved: boolean;
  /** 저장은 됐지만 확인이 필요한 항목 (BMS 변환 경고 등) */
  warnings: string[];
  error: string | null;
}

export interface ExportBatchResult {
  outputDir: string;
  totalSongs: number;
  succeeded: number;
  failed: number;
  totalBms: number;
  totalAudio: number;
  totalCover: number;
  durationMs: number;
  results: SongExportResult[];
}
