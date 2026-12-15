// SPDX-License-Identifier: GPL-3.0-or-later

import type {
  CombinedDocsDb,
  ConsoleEntry,
  DecodedCursorInfo,
  DrawCmdInfo,
  GammaGroup,
  GammaAssetEntry,
  GammaSet,
  HitCandidate,
  ImageInfo,
  ObjectInspection,
  PlayerState,
  ProjectSummary,
  RegionGenResult,
  ScriptInfo,
  SearchHit,
  Slice9GenResult,
  TemplateEntry,
  TreeNode,
  WindowInfo,
} from "../types/studio";

export interface RawWasmEngine {
  summary_json(): string;
  load_template(id: string): string;
  load_archive(name: string, bytes: Uint8Array): string;
  set_project_name(name: string): void;
  export_archive(): Uint8Array;
  export_session_zip(): Uint8Array;
  rebuild(): string;

  read_text(path: string): string | undefined;
  write_text(path: string, text: string, rebuild: boolean): string;
  create_file(path: string): string;
  write_bytes(path: string, bytes: Uint8Array, rebuild: boolean): string;
  rename_file(oldPath: string, newPath: string): string;
  delete_file(path: string, includeHiDpi: boolean): string;
  remove_hi_dpi(base1x: string): string;
  undo_project(): string;
  redo_project(): string;
  search_text_json(needle: string): string;
  find_xml_id_json(xmlId: string): string;

  decode_image_info_json(path: string): string;
  decode_image_pixels(path: string): Uint8Array;
  commit_image_rgba(
    path: string,
    width: number,
    height: number,
    rgba: Uint8Array,
    livePreviewOnly: boolean
  ): void;
  generate_2x_from_1x(base1x: string): string;
  sync_1x_from_2x(base1x: string): string;
  generate_region_from_rgba(
    path: string,
    width: number,
    height: number,
    rgba: Uint8Array,
    keyR: number,
    keyG: number,
    keyB: number,
    tolerance: number,
    applyToProject: boolean
  ): string;
  generate_9slice_json(
    bitmapFile: string,
    idPrefix: string,
    w1x: number,
    h1x: number,
    border: number
  ): string;
  upsert_bitmap_xml(
    id: string,
    file: string,
    x: number,
    y: number,
    w: number,
    h: number
  ): string;

  decode_cursor_info_json(path: string): string;
  decode_cursor_frame_rgba(path: string, frameIndex: number): Uint8Array | undefined;
  assign_cursor_slot(sourcePath: string, targetSlot: string): string;

  tick(dtMs: number): boolean;
  windows_json(): string;
  render_window_frame(windowId: number, scale: number): Uint8Array | undefined;
  render_window_frame_up_to(
    windowId: number,
    scale: number,
    maxCmds: number
  ): Uint8Array | undefined;
  pointer_down(windowId: number, x: number, y: number): boolean;
  pointer_move(windowId: number, x: number, y: number): boolean;
  pointer_up(windowId: number, x: number, y: number): boolean;
  pointer_hover(windowId: number, x: number, y: number): boolean;
  double_tap(windowId: number, x: number, y: number): boolean;
  open_window(containerId: string): string;
  close_window(containerId: string): string;
  set_window_layout(windowId: number, layoutId: string): string;
  select_color_theme(themeName: string): string;
  set_app_active(active: boolean): void;

  player_state_json(): string;
  update_player_state(
    status: string | undefined,
    volume: number | undefined,
    pan: number | undefined,
    shuffle: boolean | undefined,
    repeat: boolean | undefined,
    eqEnabled: boolean | undefined,
    trackIndex: number | undefined,
    positionMs: number | undefined,
    trackTitle: string | undefined
  ): string;

  window_tree_json(windowId: number): string;
  hit_test_json(windowId: number, x: number, y: number): string;
  hit_test_all_json(windowId: number, x: number, y: number): string;
  inspect_object_json(windowId: number, objId: number): string;
  inspect_set_param(objId: number, key: string, value: string): boolean;

  list_gamma_sets_json(): string;
  gamma_group_usage_json(): string;
  list_gamma_assets_json(): string;
  set_element_gamma_group(xmlFile: string, line: number, groupId: string): string;
  preview_gamma_set(groupsJson: string): void;
  clear_gamma_preview(): string;
  assign_default_gamma_group(groupId: string): string;
  upsert_gamma_set(themeId: string, groupsJson: string): string;

  complete_code(path: string, text: string, cursorUtf16: number, explicit: boolean): string;
  hover_code(path: string, text: string, cursorUtf16: number): string;
  resolve_code_ref(path: string, text: string, cursorUtf16: number): string;

  scripts_json(): string;
  disassemble_script(path: string): string;
  decompile_script(path: string): string;
  extract_maki_source(makiPath: string): string;
  draw_list_json(windowId: number): string;
  console_logs_json(): string;
  clear_console_logs(): void;
}

interface RawWasmModule {
  default(opts?: { module_or_path?: string }): Promise<unknown>;
  StudioEngine: {
    new (): RawWasmEngine;
    templates_json(): string;
    docs_json(): string;
    genex_slot_json(x: number, y: number): string;
  };
}

export interface DecodedFrame {
  width: number;
  height: number;
  rgba: Uint8ClampedArray;
}

function unpackHeaderFrame(buf: Uint8Array | undefined): DecodedFrame | null {
  if (!buf || buf.byteLength < 8) return null;
  const view = new DataView(buf.buffer, buf.byteOffset, buf.byteLength);
  const width = view.getUint32(0, true);
  const height = view.getUint32(4, true);
  if (width === 0 || height === 0 || buf.byteLength < 8 + width * height * 4) return null;
  const rgba = new Uint8ClampedArray(buf.buffer, buf.byteOffset + 8, width * height * 4);
  return { width, height, rgba };
}

export class StudioClient {
  private readonly raw: RawWasmEngine;
  private readonly ctor: RawWasmModule["StudioEngine"];
  private docsCache: CombinedDocsDb | null = null;
  private templatesCache: TemplateEntry[] | null = null;

  constructor(raw: RawWasmEngine, ctor: RawWasmModule["StudioEngine"]) {
    this.raw = raw;
    this.ctor = ctor;
  }

  getTemplates(): TemplateEntry[] {
    if (!this.templatesCache) {
      this.templatesCache = JSON.parse(this.ctor.templates_json()) as TemplateEntry[];
    }
    return this.templatesCache;
  }

  getDocs(): CombinedDocsDb {
    if (!this.docsCache) {
      this.docsCache = JSON.parse(this.ctor.docs_json()) as CombinedDocsDb;
    }
    return this.docsCache;
  }

  genexSlotAt(x: number, y: number): { index: number; name: string } | null {
    return JSON.parse(this.ctor.genex_slot_json(x, y));
  }

  summary(): ProjectSummary {
    return JSON.parse(this.raw.summary_json()) as ProjectSummary;
  }

  loadTemplate(id: string): ProjectSummary {
    return JSON.parse(this.raw.load_template(id)) as ProjectSummary;
  }

  loadArchive(name: string, bytes: Uint8Array): ProjectSummary {
    return JSON.parse(this.raw.load_archive(name, bytes)) as ProjectSummary;
  }

  setProjectName(name: string): void {
    this.raw.set_project_name(name);
  }

  exportArchive(): Uint8Array {
    return this.raw.export_archive();
  }

  exportSessionZip(): Uint8Array {
    return this.raw.export_session_zip();
  }

  rebuild(): ProjectSummary {
    return JSON.parse(this.raw.rebuild()) as ProjectSummary;
  }

  readText(path: string): string | null {
    const val = this.raw.read_text(path);
    return val === undefined ? null : val;
  }

  writeText(path: string, text: string, rebuild = false): ProjectSummary {
    return JSON.parse(this.raw.write_text(path, text, rebuild)) as ProjectSummary;
  }

  createFile(path: string): ProjectSummary {
    return JSON.parse(this.raw.create_file(path)) as ProjectSummary;
  }

  writeBytes(path: string, bytes: Uint8Array, rebuild = true): ProjectSummary {
    return JSON.parse(this.raw.write_bytes(path, bytes, rebuild)) as ProjectSummary;
  }

  renameFile(oldPath: string, newPath: string): ProjectSummary {
    return JSON.parse(this.raw.rename_file(oldPath, newPath)) as ProjectSummary;
  }

  deleteFile(path: string, includeHiDpi = false): ProjectSummary {
    return JSON.parse(this.raw.delete_file(path, includeHiDpi)) as ProjectSummary;
  }

  removeHiDpi(base1x: string): ProjectSummary {
    return JSON.parse(this.raw.remove_hi_dpi(base1x)) as ProjectSummary;
  }

  undoProject(): { label: string; summary: ProjectSummary } {
    return JSON.parse(this.raw.undo_project()) as { label: string; summary: ProjectSummary };
  }

  redoProject(): { label: string; summary: ProjectSummary } {
    return JSON.parse(this.raw.redo_project()) as { label: string; summary: ProjectSummary };
  }

  searchText(needle: string): SearchHit[] {
    return JSON.parse(this.raw.search_text_json(needle)) as SearchHit[];
  }

  findXmlId(xmlId: string): { path: string; line: number } | null {
    return JSON.parse(this.raw.find_xml_id_json(xmlId));
  }

  decodeImageInfo(path: string): ImageInfo {
    return JSON.parse(this.raw.decode_image_info_json(path)) as ImageInfo;
  }

  decodeImagePixels(path: string): DecodedFrame {
    const buf = this.raw.decode_image_pixels(path);
    const frame = unpackHeaderFrame(buf);
    if (!frame) throw new Error(`Failed to unpack image pixels for ${path}`);
    // Return an owned copy so JS editing never aliases WASM memory
    return {
      width: frame.width,
      height: frame.height,
      rgba: new Uint8ClampedArray(frame.rgba),
    };
  }

  commitImageRgba(
    path: string,
    width: number,
    height: number,
    rgba: Uint8ClampedArray | Uint8Array,
    livePreviewOnly: boolean
  ): void {
    const u8 = new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength);
    this.raw.commit_image_rgba(path, width, height, u8, livePreviewOnly);
  }

  generate2xFrom1x(base1x: string): ProjectSummary {
    return JSON.parse(this.raw.generate_2x_from_1x(base1x)) as ProjectSummary;
  }

  sync1xFrom2x(base1x: string): ProjectSummary {
    return JSON.parse(this.raw.sync_1x_from_2x(base1x)) as ProjectSummary;
  }

  generateRegionFromRgba(
    path: string,
    width: number,
    height: number,
    rgba: Uint8ClampedArray | Uint8Array,
    keyRgb: [number, number, number],
    tolerance: number,
    applyToProject: boolean
  ): RegionGenResult {
    const u8 = new Uint8Array(rgba.buffer, rgba.byteOffset, rgba.byteLength);
    return JSON.parse(
      this.raw.generate_region_from_rgba(
        path,
        width,
        height,
        u8,
        keyRgb[0],
        keyRgb[1],
        keyRgb[2],
        tolerance,
        applyToProject
      )
    ) as RegionGenResult;
  }

  generate9Slice(
    bitmapFile: string,
    idPrefix: string,
    w1x: number,
    h1x: number,
    border: number
  ): Slice9GenResult {
    return JSON.parse(
      this.raw.generate_9slice_json(bitmapFile, idPrefix, w1x, h1x, border)
    ) as Slice9GenResult;
  }

  upsertBitmapXml(
    id: string,
    file: string,
    x: number,
    y: number,
    w: number,
    h: number
  ): ProjectSummary {
    return JSON.parse(this.raw.upsert_bitmap_xml(id, file, x, y, w, h)) as ProjectSummary;
  }

  decodeCursorInfo(path: string): DecodedCursorInfo {
    return JSON.parse(this.raw.decode_cursor_info_json(path)) as DecodedCursorInfo;
  }

  decodeCursorFrameRgba(path: string, frameIndex: number): Uint8ClampedArray | null {
    const bytes = this.raw.decode_cursor_frame_rgba(path, frameIndex);
    return bytes ? new Uint8ClampedArray(bytes) : null;
  }

  assignCursorSlot(sourcePath: string, targetSlot: string): ProjectSummary {
    return JSON.parse(this.raw.assign_cursor_slot(sourcePath, targetSlot)) as ProjectSummary;
  }

  tick(dtMs: number): boolean {
    return this.raw.tick(dtMs);
  }

  windows(): WindowInfo[] {
    return JSON.parse(this.raw.windows_json()) as WindowInfo[];
  }

  renderWindowFrame(windowId: number, scale: number): DecodedFrame | null {
    return unpackHeaderFrame(this.raw.render_window_frame(windowId, scale));
  }

  renderWindowFrameUpTo(windowId: number, scale: number, maxCmds: number): DecodedFrame | null {
    return unpackHeaderFrame(this.raw.render_window_frame_up_to(windowId, scale, maxCmds));
  }

  pointerDown(windowId: number, x: number, y: number): boolean {
    return this.raw.pointer_down(windowId, Math.round(x), Math.round(y));
  }

  pointerMove(windowId: number, x: number, y: number): boolean {
    return this.raw.pointer_move(windowId, Math.round(x), Math.round(y));
  }

  pointerUp(windowId: number, x: number, y: number): boolean {
    return this.raw.pointer_up(windowId, Math.round(x), Math.round(y));
  }

  pointerHover(windowId: number, x: number, y: number): boolean {
    return this.raw.pointer_hover(windowId, Math.round(x), Math.round(y));
  }

  doubleTap(windowId: number, x: number, y: number): boolean {
    return this.raw.double_tap(windowId, Math.round(x), Math.round(y));
  }

  openWindow(containerId: string): ProjectSummary {
    return JSON.parse(this.raw.open_window(containerId)) as ProjectSummary;
  }

  closeWindow(containerId: string): ProjectSummary {
    return JSON.parse(this.raw.close_window(containerId)) as ProjectSummary;
  }

  setWindowLayout(windowId: number, layoutId: string): ProjectSummary {
    return JSON.parse(this.raw.set_window_layout(windowId, layoutId)) as ProjectSummary;
  }

  selectColorTheme(themeName: string): ProjectSummary {
    return JSON.parse(this.raw.select_color_theme(themeName)) as ProjectSummary;
  }

  setAppActive(active: boolean): void {
    this.raw.set_app_active(active);
  }

  playerState(): PlayerState {
    return JSON.parse(this.raw.player_state_json()) as PlayerState;
  }

  updatePlayerState(patch: {
    status?: "playing" | "paused" | "stopped";
    volume?: number;
    pan?: number;
    shuffle?: boolean;
    repeat?: boolean;
    eqEnabled?: boolean;
    trackIndex?: number;
    positionMs?: number;
    trackTitle?: string;
  }): PlayerState {
    return JSON.parse(
      this.raw.update_player_state(
        patch.status,
        patch.volume,
        patch.pan,
        patch.shuffle,
        patch.repeat,
        patch.eqEnabled,
        patch.trackIndex,
        patch.positionMs,
        patch.trackTitle
      )
    ) as PlayerState;
  }

  windowTree(windowId: number): TreeNode | null {
    return JSON.parse(this.raw.window_tree_json(windowId)) as TreeNode | null;
  }

  hitTest(windowId: number, x: number, y: number): ObjectInspection | null {
    return JSON.parse(
      this.raw.hit_test_json(windowId, Math.round(x), Math.round(y))
    ) as ObjectInspection | null;
  }

  hitTestAll(windowId: number, x: number, y: number): HitCandidate[] {
    return JSON.parse(
      this.raw.hit_test_all_json(windowId, Math.round(x), Math.round(y))
    ) as HitCandidate[];
  }

  inspectObject(windowId: number, objId: number): ObjectInspection | null {
    return JSON.parse(
      this.raw.inspect_object_json(windowId, objId)
    ) as ObjectInspection | null;
  }

  inspectSetParam(objId: number, key: string, value: string): boolean {
    return this.raw.inspect_set_param(objId, key, value);
  }

  listGammaSets(): GammaSet[] {
    return JSON.parse(this.raw.list_gamma_sets_json()) as GammaSet[];
  }

  gammaGroupUsage(): Record<string, number> {
    return JSON.parse(this.raw.gamma_group_usage_json()) as Record<string, number>;
  }

  listGammaAssets(): GammaAssetEntry[] {
    return JSON.parse(this.raw.list_gamma_assets_json()) as GammaAssetEntry[];
  }

  setElementGammaGroup(xmlFile: string, line: number, groupId: string): ProjectSummary {
    return JSON.parse(
      this.raw.set_element_gamma_group(xmlFile, line, groupId)
    ) as ProjectSummary;
  }

  previewGammaSet(groups: GammaGroup[]): void {
    this.raw.preview_gamma_set(JSON.stringify(groups));
  }

  clearGammaPreview(): ProjectSummary {
    return JSON.parse(this.raw.clear_gamma_preview()) as ProjectSummary;
  }

  assignDefaultGammaGroup(groupId: string): { count: number; summary: ProjectSummary } {
    return JSON.parse(this.raw.assign_default_gamma_group(groupId)) as {
      count: number;
      summary: ProjectSummary;
    };
  }

  upsertGammaSet(themeId: string, groups: GammaGroup[]): ProjectSummary {
    return JSON.parse(
      this.raw.upsert_gamma_set(themeId, JSON.stringify(groups))
    ) as ProjectSummary;
  }

  completeCode(
    path: string,
    text: string,
    cursorUtf16: number,
    explicit: boolean
  ): {
    from: number;
    to: number;
    items: { label: string; apply: string; kind: string; desc: string; cursorBack: number }[];
  } {
    return JSON.parse(this.raw.complete_code(path, text, cursorUtf16, explicit));
  }

  hoverCode(
    path: string,
    text: string,
    cursorUtf16: number
  ): {
    title: string;
    badge: string;
    summary: string;
    extra: string;
    docKind: string;
    docTarget: string;
    jumpFile: string;
    jumpLine: number;
  } | null {
    return JSON.parse(this.raw.hover_code(path, text, cursorUtf16));
  }

  resolveCodeRef(
    path: string,
    text: string,
    cursorUtf16: number
  ): {
    from: number;
    to: number;
    kind: "file" | "xml_def" | "doc";
    label: string;
    targetFile: string;
    targetLine: number;
    docKind: string;
    docTarget: string;
  } | null {
    return JSON.parse(this.raw.resolve_code_ref(path, text, cursorUtf16));
  }

  scripts(): ScriptInfo[] {
    return JSON.parse(this.raw.scripts_json()) as ScriptInfo[];
  }

  disassembleScript(path: string): string {
    return this.raw.disassemble_script(path);
  }

  decompileScript(path: string): string {
    return this.raw.decompile_script(path);
  }

  extractMakiSource(makiPath: string): { path: string; summary: ProjectSummary } {
    return JSON.parse(this.raw.extract_maki_source(makiPath)) as {
      path: string;
      summary: ProjectSummary;
    };
  }

  drawList(windowId: number): DrawCmdInfo[] {
    return JSON.parse(this.raw.draw_list_json(windowId)) as DrawCmdInfo[];
  }

  consoleLogs(): ConsoleEntry[] {
    return JSON.parse(this.raw.console_logs_json()) as ConsoleEntry[];
  }

  clearConsoleLogs(): void {
    this.raw.clear_console_logs();
  }
}

export async function bootStudioClient(): Promise<StudioClient> {
  // Support both Vite dev (/pkg) and GitHub Pages under /walkit-studio/ (/walkit-studio/pkg).
  const root = import.meta.env.BASE_URL.replace(/\/$/, "");
  const baseCandidates = [`${root}/pkg`, "/pkg"];

  let lastErr: unknown;
  for (const base of baseCandidates) {
    try {
      const jsUrl = `${base}/walkit_studio.js`;
      const wasmUrl = `${base}/walkit_studio_bg.wasm`;
      const mod = (await import(/* @vite-ignore */ jsUrl)) as RawWasmModule;
      await mod.default({ module_or_path: wasmUrl });
      const raw = new mod.StudioEngine();
      return new StudioClient(raw, mod.StudioEngine);
    } catch (e) {
      lastErr = e;
    }
  }
  throw lastErr instanceof Error
    ? lastErr
    : new Error(`Could not load walkit_studio WASM module: ${String(lastErr)}`);
}
