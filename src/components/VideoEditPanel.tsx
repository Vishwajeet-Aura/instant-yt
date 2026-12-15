import { useEffect, useMemo, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { Draft, DraftMediaInfo, TextLayer, VideoEditProgress, VideoEditSettings } from "../types";
import Panel from "./Panel";
import {
  IconCheck, IconCopy, IconCrop, IconFlip, IconPause, IconPlay, IconPlus,
  IconRefresh, IconRotate, IconScissors, IconTrash, IconType, IconVolume, IconWand,
} from "../icons";

const DEFAULTS: VideoEditSettings = {
  trimStartS: 0,
  trimEndS: null,
  cropPreset: "original",
  cropLeftPct: 0,
  cropRightPct: 0,
  cropTopPct: 0,
  cropBottomPct: 0,
  rotateDeg: 0,
  flipHorizontal: false,
  speed: 1,
  volume: 1,
  muted: false,
  brightness: 0,
  contrast: 1,
  saturation: 1,
  fadeIn: false,
  fadeOut: false,
  textLayers: [],
};

/** Font ids resolve to OS font files at render (no bundled fonts);
    css is the preview approximation of the same family. */
const FONTS: [string, string, string][] = [
  ["arial", "Arial", "Arial, Helvetica, sans-serif"],
  ["arial-black", "Arial Black", "'Arial Black', Arial, sans-serif"],
  ["impact", "Impact", "Impact, 'Arial Narrow Bold', sans-serif"],
  ["verdana", "Verdana", "Verdana, Geneva, sans-serif"],
  ["tahoma", "Tahoma", "Tahoma, Geneva, sans-serif"],
  ["segoe", "Segoe UI", "'Segoe UI', system-ui, sans-serif"],
  ["calibri", "Calibri", "Calibri, Carlito, sans-serif"],
  ["trebuchet", "Trebuchet MS", "'Trebuchet MS', sans-serif"],
  ["georgia", "Georgia", "Georgia, serif"],
  ["times", "Times New Roman", "'Times New Roman', Times, serif"],
  ["courier", "Courier New", "'Courier New', Courier, monospace"],
  ["comic", "Comic Sans MS", "'Comic Sans MS', 'Comic Neue', cursive"],
  ["dejavu", "DejaVu Sans", "'DejaVu Sans', Arial, sans-serif"],
  ["noto", "Noto Sans", "'Noto Sans', 'Segoe UI', sans-serif"],
];
const fontCss = (id: string) => FONTS.find(([f]) => f === id)?.[2] ?? "Arial, sans-serif";
const COLOR_PRESETS = ["#ffffff", "#000000", "#a3e635", "#facc15", "#f87171", "#38bdf8", "#e879f9", "#fb923c"];

function newLayer(): TextLayer {
  return {
    id: Math.random().toString(36).slice(2, 10),
    text: "Your text",
    fontFamily: "arial",
    sizePct: 6,
    color: "#ffffff",
    bold: true,
    italic: false,
    outlineColor: "#000000",
    outlineWidth: 3,
    bgEnabled: false,
    bgColor: "#000000",
    bgOpacity: 0.45,
    xPct: 50,
    yPct: 82,
    align: "center",
    startS: 0,
    endS: null,
    fade: false,
  };
}

/** Output-timeline time for layer visibility (trim + speed applied). */
function layerOpacity(layer: TextLayer, outNow: number, outDuration: number): number {
  const end = layer.endS ?? outDuration;
  if (outNow < layer.startS || outNow > end) return 0;
  if (!layer.fade) return 1;
  const d = Math.min(0.5, (end - layer.startS) / 2);
  if (d <= 0) return 1;
  if (outNow < layer.startS + d) return (outNow - layer.startS) / d;
  if (outNow > end - d) return Math.max(0, (end - outNow) / d);
  return 1;
}

const CROP_PRESETS: [VideoEditSettings["cropPreset"], string][] = [
  ["original", "Original"],
  ["9:16", "9:16 Shorts"],
  ["1:1", "1:1"],
  ["4:5", "4:5"],
  ["16:9", "16:9"],
  ["free", "Free"],
];
const SPEEDS = [0.5, 0.75, 1, 1.25, 1.5, 2];

function fmtTime(s: number): string {
  if (!Number.isFinite(s) || s < 0) s = 0;
  const m = Math.floor(s / 60);
  const sec = s - m * 60;
  return `${m}:${sec.toFixed(1).padStart(4, "0")}`;
}
function aspectLabel(w: number, h: number): string {
  const r = w / h;
  const known: [number, string][] = [[9 / 16, "9:16"], [3 / 4, "3:4"], [4 / 5, "4:5"], [1, "1:1"], [4 / 3, "4:3"], [16 / 9, "16:9"]];
  for (const [v, label] of known) if (Math.abs(r - v) < 0.02) return label;
  return r.toFixed(2) + ":1";
}
function parseTime(text: string): number | null {
  const t = text.trim();
  if (!t) return null;
  const parts = t.split(":").map((p) => Number(p));
  if (parts.some((p) => Number.isNaN(p) || p < 0)) return null;
  if (parts.length === 1) return parts[0];
  if (parts.length === 2) return parts[0] * 60 + parts[1];
  if (parts.length === 3) return parts[0] * 3600 + parts[1] * 60 + parts[2];
  return null;
}

function Slider({ label, value, min, max, step, display, onChange }: {
  label: string; value: number; min: number; max: number; step: number;
  display: string; onChange: (v: number) => void;
}) {
  const pct = ((value - min) / (max - min)) * 100;
  return (
    <label className="ve-slider">
      <span className="ve-slider-head">
        <span>{label}</span>
        <span className="ve-slider-val">{display}</span>
      </span>
      <input
        type="range" min={min} max={max} step={step} value={value}
        style={{ ["--fill" as string]: `${pct}%` }}
        onChange={(e) => onChange(Number(e.target.value))}
        aria-label={label}
      />
    </label>
  );
}

export default function VideoEditPanel({ draft, visible = true, onDraftChange, onNotice, onError }: {
  draft: Draft;
  visible?: boolean;
  onDraftChange: (d: Draft) => void;
  onNotice: (msg: string) => void;
  onError: (msg: string) => void;
}) {
  const [info, setInfo] = useState<DraftMediaInfo | null>(null);
  const [infoError, setInfoError] = useState<string | null>(null);
  const [settings, setSettings] = useState<VideoEditSettings>(DEFAULTS);
  const [savedJson, setSavedJson] = useState<string | null>(null);
  const [playing, setPlaying] = useState(false);
  const [now, setNow] = useState(0);
  const [loopTrim, setLoopTrim] = useState(true);
  const [showEdited, setShowEdited] = useState(false);
  const [rendering, setRendering] = useState<number | null>(null);
  const [selectedLayerId, setSelectedLayerId] = useState<string | null>(null);
  const [frameSize, setFrameSize] = useState({ w: 0, h: 0 });
  const videoRef = useRef<HTMLVideoElement | null>(null);
  const frameRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const settingsRef = useRef(settings);
  settingsRef.current = settings;
  const loopRef = useRef(loopTrim);
  loopRef.current = loopTrim;

  const duration = info?.durationS ?? 0;
  const trimEnd = settings.trimEndS ?? duration;
  const dirty = JSON.stringify(settings) !== savedJson;

  // Load media info + persisted settings whenever the draft changes.
  useEffect(() => {
    let cancelled = false;
    setInfo(null);
    setInfoError(null);
    setShowEdited(false);
    setPlaying(false);
    setNow(0);
    let initial = DEFAULTS;
    if (draft.editJson) {
      try { initial = { ...DEFAULTS, ...JSON.parse(draft.editJson) }; } catch { /* keep defaults */ }
    }
    setSettings(initial);
    setSavedJson(JSON.stringify(initial));
    api.draftMediaInfo(draft.id)
      .then((i) => { if (!cancelled) setInfo(i); })
      .catch((e) => { if (!cancelled) setInfoError(String(e)); });
    return () => { cancelled = true; };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draft.id]);

  // Track preview frame size so text overlays scale like the render.
  useEffect(() => {
    const el = frameRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => {
      setFrameSize({ w: el.clientWidth, h: el.clientHeight });
    });
    ro.observe(el);
    setFrameSize({ w: el.clientWidth, h: el.clientHeight });
    return () => ro.disconnect();
  }, [info]);

  // Pause preview when its tab is hidden (component stays mounted).
  useEffect(() => {
    if (!visible) videoRef.current?.pause();
  }, [visible]);

  // Render progress events.
  useEffect(() => {
    const un = listen<VideoEditProgress>("video-edit-progress", (ev) => {
      if (ev.payload.draftId !== draft.id) return;
      if (ev.payload.status === "rendering") setRendering(ev.payload.percent);
      else setRendering(null);
    });
    return () => { void un.then((f) => f()); };
  }, [draft.id]);

  // Live-apply playback-affecting settings to the preview element.
  useEffect(() => {
    const v = videoRef.current;
    if (!v) return;
    v.playbackRate = settings.speed;
    v.volume = Math.min(1, settings.volume);
    v.muted = settings.muted;
  }, [settings.speed, settings.volume, settings.muted, showEdited, info]);

  function patch(p: Partial<VideoEditSettings>) {
    setSettings((s) => ({ ...s, ...p }));
  }

  const layers = settings.textLayers ?? [];
  const selectedLayer = layers.find((l) => l.id === selectedLayerId) ?? null;
  function patchLayer(id: string, p: Partial<TextLayer>) {
    setSettings((s) => ({
      ...s,
      textLayers: (s.textLayers ?? []).map((l) => (l.id === id ? { ...l, ...p } : l)),
    }));
  }
  function addLayer() {
    const layer = newLayer();
    // Stack new layers slightly above the previous one.
    layer.yPct = Math.max(12, 82 - layers.length * 12);
    patch({ textLayers: [...layers, layer] });
    setSelectedLayerId(layer.id);
  }
  function moveLayer(id: string, dir: -1 | 1) {
    const idx = layers.findIndex((l) => l.id === id);
    const next = idx + dir;
    if (idx < 0 || next < 0 || next >= layers.length) return;
    const copy = [...layers];
    [copy[idx], copy[next]] = [copy[next], copy[idx]];
    patch({ textLayers: copy });
  }
  function dragLayer(e: ReactPointerEvent, layer: TextLayer) {
    e.preventDefault();
    e.stopPropagation();
    setSelectedLayerId(layer.id);
    const stage = stageRef.current;
    if (!stage) return;
    const rect = stage.getBoundingClientRect();
    const move = (ev: PointerEvent) => {
      const x = ((ev.clientX - rect.left) / rect.width) * 100;
      const y = ((ev.clientY - rect.top) / rect.height) * 100;
      patchLayer(layer.id, {
        xPct: Math.round(Math.max(0, Math.min(100, x)) * 10) / 10,
        yPct: Math.round(Math.max(0, Math.min(100, y)) * 10) / 10,
      });
    };
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  function seek(t: number) {
    const v = videoRef.current;
    if (!v) return;
    v.currentTime = Math.max(0, Math.min(duration || t, t));
    setNow(v.currentTime);
  }

  function togglePlay() {
    const v = videoRef.current;
    if (!v) return;
    if (v.paused) {
      // Start inside the trim region when looping it.
      if (loopRef.current && (v.currentTime < settingsRef.current.trimStartS || v.currentTime >= (settingsRef.current.trimEndS ?? Infinity))) {
        v.currentTime = settingsRef.current.trimStartS;
      }
      void v.play();
    } else {
      v.pause();
    }
  }

  function onTimeUpdate() {
    const v = videoRef.current;
    if (!v) return;
    setNow(v.currentTime);
    const s = settingsRef.current;
    const end = s.trimEndS ?? duration;
    if (loopRef.current && !showEdited && end > s.trimStartS && v.currentTime >= end) {
      v.currentTime = s.trimStartS;
    }
  }

  async function apply() {
    setRendering(0);
    try {
      const updated = await api.applyVideoEdit(draft.id, settings);
      onDraftChange(updated);
      setSavedJson(JSON.stringify(settings));
      setShowEdited(true);
      const fresh = await api.draftMediaInfo(draft.id).catch(() => null);
      if (fresh) setInfo(fresh);
      onNotice("Edited video rendered — uploads will use the edited version.");
    } catch (e) {
      onError(String(e));
    } finally {
      setRendering(null);
    }
  }

  async function convertToShorts() {
    setRendering(0);
    try {
      const updated = await api.convertDraftToShorts(draft.id);
      onDraftChange(updated);
      setShowEdited(true);
      const fresh = await api.draftMediaInfo(draft.id).catch(() => null);
      if (fresh) setInfo(fresh);
      onNotice("Converted to Shorts format (9:16, max 3:00) — uploads will post as a Short.");
    } catch (e) {
      onError(String(e));
    } finally {
      setRendering(null);
    }
  }

  async function reset() {
    try {
      const updated = await api.resetVideoEdit(draft.id);
      onDraftChange(updated);
      setSettings(DEFAULTS);
      setSavedJson(JSON.stringify(DEFAULTS));
      setShowEdited(false);
      const fresh = await api.draftMediaInfo(draft.id).catch(() => null);
      if (fresh) setInfo(fresh);
      onNotice("Edit removed — uploads will use the original video.");
    } catch (e) { onError(String(e)); }
  }

  // Crop overlay geometry (% insets of the preview frame).
  const overlay = useMemo(() => {
    if (settings.cropPreset === "free") {
      return {
        left: settings.cropLeftPct, right: settings.cropRightPct,
        top: settings.cropTopPct, bottom: settings.cropBottomPct,
      };
    }
    if (settings.cropPreset === "original" || !info?.width || !info?.height) return null;
    const ratios: Record<string, number> = { "9:16": 9 / 16, "1:1": 1, "4:5": 4 / 5, "16:9": 16 / 9 };
    const target = ratios[settings.cropPreset];
    const src = info.width / info.height;
    if (Math.abs(src - target) < 0.01) return null;
    if (src > target) {
      const side = ((1 - target / src) / 2) * 100;
      return { left: side, right: side, top: 0, bottom: 0 };
    }
    const side = ((1 - src / target) / 2) * 100;
    return { left: 0, right: 0, top: side, bottom: side };
  }, [settings, info]);

  const previewSrc = showEdited && info?.editedPreviewUrl ? info.editedPreviewUrl : info?.previewUrl;
  const outDuration = duration > 0 ? (trimEnd - settings.trimStartS) / settings.speed : 0;

  return (
    <Panel id="video-edit" title="Video edit" icon={<IconScissors size={16} />} className="ve-panel">
      {infoError && <p className="field-hint">{infoError}</p>}
      {!info && !infoError && <div className="skeleton" style={{ height: 220 }} />}
      {info && !info.sourcePath && (
        <p className="field-hint">
          This draft's video isn't downloaded yet. Download it from the Library first, then trim and edit it here.
        </p>
      )}
      {info?.sourcePath && (
        <>
          <div className="ve-meta-row">
            {info.width && info.height && (
              <span className="ve-dim-badge num">
                {info.width}×{info.height} · {aspectLabel(info.width, info.height)}
                {info.kind === "short" ? " · Short" : ""}
                {info.rotation ? ` · rotation ${info.rotation}°` : ""}
              </span>
            )}
            {info.uploadWidth && info.uploadHeight
              && (info.uploadWidth !== info.width || info.uploadHeight !== info.height) && (
              <span className="field-hint">
                Upload file: {info.uploadWidth}×{info.uploadHeight} · {aspectLabel(info.uploadWidth, info.uploadHeight)}
              </span>
            )}
          </div>
          {info.shortsIssue && (
            <div className="banner ve-shorts-warn" role="alert">
              <span>
                <strong>{info.shortsIssue}.</strong>{" "}
                Posted like this it lands as a regular video, not a Short.
                It auto-converts on upload, or convert now:
              </span>
              <button type="button" disabled={rendering !== null} onClick={() => void convertToShorts()}>
                {rendering !== null ? <><span className="spinner" /> Converting…</> : "Convert to 9:16"}
              </button>
            </div>
          )}
          <div className="ve-stage">
            <div
              ref={frameRef}
              className="ve-frame"
              style={{
                aspectRatio: info.width && info.height ? `${info.width} / ${info.height}` : "16 / 9",
                maxHeight: settings.rotateDeg === 90 || settings.rotateDeg === 270 ? 420 : undefined,
              }}
            >
              {previewSrc && (
                <video
                  key={previewSrc}
                  ref={videoRef}
                  src={previewSrc}
                  preload="metadata"
                  playsInline
                  onClick={togglePlay}
                  onPlay={() => setPlaying(true)}
                  onPause={() => setPlaying(false)}
                  onTimeUpdate={onTimeUpdate}
                  onLoadedMetadata={(e) => {
                    e.currentTarget.playbackRate = settingsRef.current.speed;
                    e.currentTarget.volume = Math.min(1, settingsRef.current.volume);
                    e.currentTarget.muted = settingsRef.current.muted;
                  }}
                  style={showEdited ? undefined : {
                    filter: `brightness(${1 + settings.brightness}) contrast(${settings.contrast}) saturate(${settings.saturation})`,
                    transform: `rotate(${settings.rotateDeg}deg)${settings.flipHorizontal ? " scaleX(-1)" : ""}`,
                  }}
                />
              )}
              {!showEdited && overlay && (
                <div
                  className="ve-crop-guide"
                  style={{
                    left: `${overlay.left}%`, right: `${overlay.right}%`,
                    top: `${overlay.top}%`, bottom: `${overlay.bottom}%`,
                  }}
                />
              )}
              {!showEdited && layers.length > 0 && (
                <div
                  ref={stageRef}
                  className="ve-text-stage"
                  style={overlay ? {
                    left: `${overlay.left}%`, right: `${overlay.right}%`,
                    top: `${overlay.top}%`, bottom: `${overlay.bottom}%`,
                  } : undefined}
                >
                  {layers.map((layer) => {
                    const stageH = frameSize.h * (overlay ? 1 - (overlay.top + overlay.bottom) / 100 : 1);
                    const outNow = (now - settings.trimStartS) / settings.speed;
                    const opacity = layerOpacity(layer, outNow, outDuration);
                    const fontPx = Math.max(8, (layer.sizePct / 100) * stageH);
                    const outlinePx = (layer.outlineWidth * stageH) / 1080;
                    return (
                      <div
                        key={layer.id}
                        className={`ve-text-layer${layer.id === selectedLayerId ? " selected" : ""}`}
                        style={{
                          left: `${layer.xPct}%`,
                          top: `${layer.yPct}%`,
                          fontFamily: fontCss(layer.fontFamily),
                          fontSize: fontPx,
                          fontWeight: layer.bold ? 700 : 400,
                          fontStyle: layer.italic ? "italic" : "normal",
                          color: layer.color,
                          textAlign: layer.align,
                          opacity,
                          background: layer.bgEnabled
                            ? `color-mix(in srgb, ${layer.bgColor} ${Math.round(layer.bgOpacity * 100)}%, transparent)`
                            : undefined,
                          padding: layer.bgEnabled ? `${fontPx * 0.28}px ${fontPx * 0.4}px` : undefined,
                          textShadow: outlinePx > 0.2
                            ? `${outlinePx}px 0 0 ${layer.outlineColor}, ${-outlinePx}px 0 0 ${layer.outlineColor}, 0 ${outlinePx}px 0 ${layer.outlineColor}, 0 ${-outlinePx}px 0 ${layer.outlineColor}`
                            : undefined,
                        }}
                        onPointerDown={(e) => dragLayer(e, layer)}
                        title="Drag to position"
                      >
                        {layer.text || " "}
                      </div>
                    );
                  })}
                </div>
              )}
              {draft.editedPath && (
                <span className={`ve-badge${showEdited ? " edited" : ""}`}>
                  {showEdited ? "Edited version" : "Original"}
                </span>
              )}
            </div>
          </div>

          <div className="ve-transport">
            <button type="button" className="ve-play" onClick={togglePlay} aria-label={playing ? "Pause" : "Play"}>
              {playing ? <IconPause size={16} /> : <IconPlay size={16} />}
            </button>
            <span className="ve-time num">{fmtTime(now)} / {fmtTime(duration)}</span>
            <div className="ve-seek">
              {duration > 0 && (
                <span
                  className="ve-trim-region"
                  style={{
                    left: `${(settings.trimStartS / duration) * 100}%`,
                    width: `${Math.max(0, ((trimEnd - settings.trimStartS) / duration) * 100)}%`,
                  }}
                />
              )}
              <input
                type="range" min={0} max={duration || 0} step={0.05} value={Math.min(now, duration || 0)}
                style={{ ["--fill" as string]: duration ? `${(now / duration) * 100}%` : "0%" }}
                onChange={(e) => seek(Number(e.target.value))}
                aria-label="Seek"
              />
            </div>
            {draft.editedPath && (
              <button type="button" className="preset-chip" onClick={() => setShowEdited((v) => !v)}>
                {showEdited ? "View original" : "View edited"}
              </button>
            )}
          </div>

          <div className="ve-grid">
            <section className="ve-group">
              <h4><IconScissors size={14} /> Trim</h4>
              <Slider
                label="Start" value={settings.trimStartS} min={0} max={Math.max(0, trimEnd - 0.1)} step={0.1}
                display={fmtTime(settings.trimStartS)}
                onChange={(v) => { patch({ trimStartS: v }); seek(v); }}
              />
              <Slider
                label="End" value={trimEnd} min={settings.trimStartS + 0.1} max={duration || 0} step={0.1}
                display={fmtTime(trimEnd)}
                onChange={(v) => patch({ trimEndS: v >= duration - 0.05 ? null : v })}
              />
              <div className="ve-row">
                <button type="button" className="preset-chip" onClick={() => patch({ trimStartS: Math.min(now, trimEnd - 0.1) })}>
                  Set start at playhead
                </button>
                <button type="button" className="preset-chip" onClick={() => patch({ trimEndS: Math.max(now, settings.trimStartS + 0.1) })}>
                  Set end at playhead
                </button>
                <label className="check ve-check">
                  <input type="checkbox" className="checkbox" checked={loopTrim}
                    onChange={(e) => setLoopTrim(e.target.checked)} />
                  Loop trim
                </label>
              </div>
              <div className="ve-row ve-time-inputs">
                <label>Start
                  <input
                    key={`s-${settings.trimStartS}`} defaultValue={fmtTime(settings.trimStartS)}
                    onBlur={(e) => {
                      const v = parseTime(e.target.value);
                      if (v !== null) patch({ trimStartS: Math.max(0, Math.min(v, trimEnd - 0.1)) });
                      e.target.value = fmtTime(settingsRef.current.trimStartS);
                    }}
                    aria-label="Trim start (m:ss.s)"
                  />
                </label>
                <label>End
                  <input
                    key={`e-${trimEnd}`} defaultValue={fmtTime(trimEnd)}
                    onBlur={(e) => {
                      const v = parseTime(e.target.value);
                      if (v !== null) patch({ trimEndS: v >= duration - 0.05 ? null : Math.max(v, settings.trimStartS + 0.1) });
                      e.target.value = fmtTime(settingsRef.current.trimEndS ?? duration);
                    }}
                    aria-label="Trim end (m:ss.s)"
                  />
                </label>
                <span className="field-hint">Output ≈ {fmtTime(outDuration)}</span>
              </div>
            </section>

            <section className="ve-group">
              <h4><IconCrop size={14} /> Crop / aspect</h4>
              <div className="ve-chips">
                {CROP_PRESETS.map(([value, label]) => (
                  <button
                    key={value} type="button"
                    className={`preset-chip${settings.cropPreset === value ? " active" : ""}`}
                    onClick={() => patch({ cropPreset: value })}
                  >
                    {label}
                  </button>
                ))}
              </div>
              {settings.cropPreset === "free" && (
                <>
                  <Slider label="Left" value={settings.cropLeftPct} min={0} max={45} step={1}
                    display={`${settings.cropLeftPct}%`} onChange={(v) => patch({ cropLeftPct: v })} />
                  <Slider label="Right" value={settings.cropRightPct} min={0} max={45} step={1}
                    display={`${settings.cropRightPct}%`} onChange={(v) => patch({ cropRightPct: v })} />
                  <Slider label="Top" value={settings.cropTopPct} min={0} max={45} step={1}
                    display={`${settings.cropTopPct}%`} onChange={(v) => patch({ cropTopPct: v })} />
                  <Slider label="Bottom" value={settings.cropBottomPct} min={0} max={45} step={1}
                    display={`${settings.cropBottomPct}%`} onChange={(v) => patch({ cropBottomPct: v })} />
                </>
              )}
              <div className="ve-row">
                <button type="button" className="preset-chip"
                  onClick={() => patch({ rotateDeg: ((settings.rotateDeg + 90) % 360) as VideoEditSettings["rotateDeg"] })}>
                  <IconRotate size={13} /> Rotate {settings.rotateDeg}°
                </button>
                <button type="button" className={`preset-chip${settings.flipHorizontal ? " active" : ""}`}
                  onClick={() => patch({ flipHorizontal: !settings.flipHorizontal })}>
                  <IconFlip size={13} /> Flip
                </button>
              </div>
            </section>

            <section className="ve-group">
              <h4><IconVolume size={14} /> Speed &amp; sound</h4>
              <div className="ve-chips">
                {SPEEDS.map((sp) => (
                  <button
                    key={sp} type="button"
                    className={`preset-chip${settings.speed === sp ? " active" : ""}`}
                    onClick={() => patch({ speed: sp })}
                  >
                    {sp}×
                  </button>
                ))}
              </div>
              <Slider
                label="Volume" value={settings.volume} min={0} max={1.5} step={0.05}
                display={`${Math.round(settings.volume * 100)}%`}
                onChange={(v) => patch({ volume: v, muted: v === 0 ? settings.muted : false })}
              />
              <div className="ve-row">
                <label className="check ve-check">
                  <input type="checkbox" className="checkbox" checked={settings.muted}
                    onChange={(e) => patch({ muted: e.target.checked })} />
                  Mute audio
                </label>
                {!info.hasAudio && <span className="field-hint">Source has no audio track</span>}
              </div>
            </section>

            <section className="ve-group">
              <h4><IconWand size={14} /> Colour &amp; fades</h4>
              <Slider label="Brightness" value={settings.brightness} min={-0.5} max={0.5} step={0.01}
                display={settings.brightness.toFixed(2)} onChange={(v) => patch({ brightness: v })} />
              <Slider label="Contrast" value={settings.contrast} min={0.5} max={1.5} step={0.01}
                display={settings.contrast.toFixed(2)} onChange={(v) => patch({ contrast: v })} />
              <Slider label="Saturation" value={settings.saturation} min={0} max={2} step={0.01}
                display={settings.saturation.toFixed(2)} onChange={(v) => patch({ saturation: v })} />
              <div className="ve-row">
                <label className="check ve-check">
                  <input type="checkbox" className="checkbox" checked={settings.fadeIn}
                    onChange={(e) => patch({ fadeIn: e.target.checked })} />
                  Fade in
                </label>
                <label className="check ve-check">
                  <input type="checkbox" className="checkbox" checked={settings.fadeOut}
                    onChange={(e) => patch({ fadeOut: e.target.checked })} />
                  Fade out
                </label>
              </div>
            </section>
          </div>

          <section className="ve-group ve-text-group">
            <h4><IconType size={14} /> Text overlays</h4>
            {layers.length === 0 ? (
              <p className="field-hint" style={{ margin: "0 0 10px" }}>
                Burn text into the video — product name, price, "link in
                comments". Drag it on the preview to position.
              </p>
            ) : (
              <div className="ve-layer-list">
                {layers.map((layer, i) => (
                  <div
                    key={layer.id}
                    className={`ve-layer-row${layer.id === selectedLayerId ? " active" : ""}`}
                    onClick={() => setSelectedLayerId(layer.id)}
                  >
                    <span className="ve-layer-name" style={{ fontFamily: fontCss(layer.fontFamily), color: layer.color }}>
                      {layer.text.split("\n")[0] || "(empty)"}
                    </span>
                    <span className="ve-layer-actions" onClick={(e) => e.stopPropagation()}>
                      <button type="button" className="ghost" title="Move up (renders below later layers)"
                        disabled={i === 0} onClick={() => moveLayer(layer.id, -1)}>↑</button>
                      <button type="button" className="ghost" title="Move down (renders on top)"
                        disabled={i === layers.length - 1} onClick={() => moveLayer(layer.id, 1)}>↓</button>
                      <button type="button" className="ghost" title="Duplicate layer"
                        onClick={() => {
                          const copy = { ...layer, id: Math.random().toString(36).slice(2, 10), yPct: Math.min(95, layer.yPct + 8) };
                          patch({ textLayers: [...layers, copy] });
                          setSelectedLayerId(copy.id);
                        }}>
                        <IconCopy size={13} />
                      </button>
                      <button type="button" className="ghost danger" title="Delete layer"
                        onClick={() => {
                          patch({ textLayers: layers.filter((l) => l.id !== layer.id) });
                          if (selectedLayerId === layer.id) setSelectedLayerId(null);
                        }}>
                        <IconTrash size={13} />
                      </button>
                    </span>
                  </div>
                ))}
              </div>
            )}
            <button type="button" onClick={addLayer}>
              <IconPlus size={14} /> Add text
            </button>

            {selectedLayer && (
              <div className="ve-layer-editor">
                <label className="field">
                  <span className="field-head">Text</span>
                  <textarea rows={2} value={selectedLayer.text}
                    placeholder="Text burned into the video…"
                    onChange={(e) => patchLayer(selectedLayer.id, { text: e.target.value })} />
                </label>
                <div className="ve-layer-grid">
                  <label className="field">
                    <span className="field-head">Font</span>
                    <select value={selectedLayer.fontFamily}
                      style={{ fontFamily: fontCss(selectedLayer.fontFamily) }}
                      onChange={(e) => patchLayer(selectedLayer.id, { fontFamily: e.target.value })}>
                      {FONTS.map(([id, label, css]) => (
                        <option key={id} value={id} style={{ fontFamily: css }}>{label}</option>
                      ))}
                    </select>
                  </label>
                  <div className="field">
                    <span className="field-head">Style</span>
                    <div className="ve-chips" style={{ marginBottom: 0 }}>
                      <button type="button" className={`preset-chip${selectedLayer.bold ? " active" : ""}`}
                        style={{ fontWeight: 800 }}
                        onClick={() => patchLayer(selectedLayer.id, { bold: !selectedLayer.bold })}>B</button>
                      <button type="button" className={`preset-chip${selectedLayer.italic ? " active" : ""}`}
                        style={{ fontStyle: "italic" }}
                        onClick={() => patchLayer(selectedLayer.id, { italic: !selectedLayer.italic })}>I</button>
                      {(["left", "center", "right"] as const).map((a) => (
                        <button key={a} type="button"
                          className={`preset-chip${selectedLayer.align === a ? " active" : ""}`}
                          onClick={() => patchLayer(selectedLayer.id, { align: a })}>
                          {a === "left" ? "⇤" : a === "center" ? "↔" : "⇥"}
                        </button>
                      ))}
                    </div>
                  </div>
                </div>
                <Slider label="Size" value={selectedLayer.sizePct} min={2} max={20} step={0.25}
                  display={`${selectedLayer.sizePct.toFixed(2).replace(/\.?0+$/, "")}% of height`}
                  onChange={(v) => patchLayer(selectedLayer.id, { sizePct: v })} />
                <div className="ve-layer-grid">
                  <div className="field">
                    <span className="field-head">Text colour</span>
                    <div className="ve-color-row">
                      <input type="color" value={selectedLayer.color}
                        onChange={(e) => patchLayer(selectedLayer.id, { color: e.target.value })}
                        aria-label="Text colour" />
                      {COLOR_PRESETS.map((c) => (
                        <button key={c} type="button" className="ve-swatch" title={c}
                          style={{ background: c }}
                          onClick={() => patchLayer(selectedLayer.id, { color: c })} />
                      ))}
                    </div>
                  </div>
                  <div className="field">
                    <span className="field-head">Outline colour</span>
                    <div className="ve-color-row">
                      <input type="color" value={selectedLayer.outlineColor}
                        onChange={(e) => patchLayer(selectedLayer.id, { outlineColor: e.target.value })}
                        aria-label="Outline colour" />
                      {COLOR_PRESETS.map((c) => (
                        <button key={c} type="button" className="ve-swatch" title={c}
                          style={{ background: c }}
                          onClick={() => patchLayer(selectedLayer.id, { outlineColor: c })} />
                      ))}
                    </div>
                  </div>
                </div>
                <Slider label="Outline width" value={selectedLayer.outlineWidth} min={0} max={12} step={0.5}
                  display={selectedLayer.outlineWidth === 0 ? "off" : `${selectedLayer.outlineWidth}px`}
                  onChange={(v) => patchLayer(selectedLayer.id, { outlineWidth: v })} />
                <div className="ve-row" style={{ marginTop: 0, marginBottom: 10 }}>
                  <label className="check ve-check">
                    <input type="checkbox" className="checkbox" checked={selectedLayer.bgEnabled}
                      onChange={(e) => patchLayer(selectedLayer.id, { bgEnabled: e.target.checked })} />
                    Background box
                  </label>
                  {selectedLayer.bgEnabled && (
                    <input type="color" value={selectedLayer.bgColor}
                      onChange={(e) => patchLayer(selectedLayer.id, { bgColor: e.target.value })}
                      aria-label="Background colour" />
                  )}
                </div>
                {selectedLayer.bgEnabled && (
                  <Slider label="Box opacity" value={selectedLayer.bgOpacity} min={0.1} max={1} step={0.05}
                    display={`${Math.round(selectedLayer.bgOpacity * 100)}%`}
                    onChange={(v) => patchLayer(selectedLayer.id, { bgOpacity: v })} />
                )}
                <div className="ve-layer-grid">
                  <Slider label="Position X" value={selectedLayer.xPct} min={0} max={100} step={0.5}
                    display={`${selectedLayer.xPct}%`}
                    onChange={(v) => patchLayer(selectedLayer.id, { xPct: v })} />
                  <Slider label="Position Y" value={selectedLayer.yPct} min={0} max={100} step={0.5}
                    display={`${selectedLayer.yPct}%`}
                    onChange={(v) => patchLayer(selectedLayer.id, { yPct: v })} />
                </div>
                <div className="ve-row ve-time-inputs">
                  <label>Show from
                    <input
                      key={`ls-${selectedLayer.id}-${selectedLayer.startS}`}
                      defaultValue={fmtTime(selectedLayer.startS)}
                      onBlur={(e) => {
                        const v = parseTime(e.target.value);
                        if (v !== null) patchLayer(selectedLayer.id, { startS: Math.max(0, v) });
                      }}
                      aria-label="Text start (m:ss.s into clip)"
                    />
                  </label>
                  <label>Until
                    <input
                      key={`le-${selectedLayer.id}-${selectedLayer.endS ?? "end"}`}
                      defaultValue={selectedLayer.endS === null ? "" : fmtTime(selectedLayer.endS)}
                      placeholder="end"
                      onBlur={(e) => {
                        const v = parseTime(e.target.value);
                        patchLayer(selectedLayer.id, { endS: v === null ? null : Math.max(v, selectedLayer.startS + 0.1) });
                      }}
                      aria-label="Text end (blank = whole clip)"
                    />
                  </label>
                  <label className="check ve-check">
                    <input type="checkbox" className="checkbox" checked={selectedLayer.fade}
                      onChange={(e) => patchLayer(selectedLayer.id, { fade: e.target.checked })} />
                    Fade in/out
                  </label>
                  <span className="field-hint">Times are into the trimmed clip; blank end = whole video.</span>
                </div>
              </div>
            )}
          </section>

          {rendering !== null && (
            <div className="ve-render" role="status">
              <span className="spinner" />
              <span>Rendering edited video… {Math.round(rendering)}%</span>
              <span className="progress ve-render-bar"><span style={{ width: `${rendering}%` }} /></span>
            </div>
          )}

          <div className="ve-actions">
            <button
              type="button" className="primary"
              disabled={rendering !== null || (!dirty && !!draft.editedPath)}
              onClick={() => void apply()}
            >
              {rendering !== null
                ? <><span className="spinner" /> Rendering…</>
                : <><IconCheck size={15} /> {draft.editedPath ? "Re-render edit" : "Apply edit"}</>}
            </button>
            {draft.editedPath && (
              <button type="button" disabled={rendering !== null} onClick={() => void reset()}>
                <IconRefresh size={14} /> Reset to original
              </button>
            )}
            <span className="field-hint">
              {draft.editedPath
                ? dirty
                  ? "Settings changed — re-render to update the upload file. Original stays untouched."
                  : "Uploads use the edited version. Original stays untouched."
                : "Renders a new file; the downloaded original is never overwritten."}
            </span>
          </div>
        </>
      )}
    </Panel>
  );
}
