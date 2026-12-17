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
