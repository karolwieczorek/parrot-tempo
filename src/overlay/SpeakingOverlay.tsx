import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { Pause, Pin, Play, SkipBack, SkipForward, X } from "lucide-react";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type WheelEvent as ReactWheelEvent,
} from "react";
import { useTranslation } from "react-i18next";
import { commands } from "@/bindings";
import { PixelParrot } from "./PixelParrot";
import "./SpeakingOverlay.css";

type OverlayState = "processing" | "speaking" | "nothing-selected";

interface ShowPayload {
  state: OverlayState;
  text: string | null;
  speed: number;
  /** The app the text was read from, when known. */
  source: string | null;
}

/** PlaybackProgress in src-tauri/src/managers/tts.rs. Times in seconds. */
interface Progress {
  played: number;
  buffered: number;
  total: number;
  total_exact: boolean;
  piece: number;
  pieces: number;
  speed: number;
  preparing: boolean;
  paused: boolean;
}

/** Speeds the chip steps through. Speech is generated at the chosen speed. */
const SPEEDS = [0.75, 1, 1.25, 1.5, 2];
/** The expanded panel collapses this long after the mouse leaves it. */
const COLLAPSE_DELAY_MS = 1500;
/** Matches the height transition in SpeakingOverlay.css. */
const RESIZE_TRANSITION_MS = 160;
const EPSILON = 0.001;

/** The next speed up (`direction` > 0) or down, staying within SPEEDS. */
function stepSpeed(speed: number, direction: number): number {
  if (direction > 0) {
    return SPEEDS.find((s) => s > speed + EPSILON) ?? SPEEDS[SPEEDS.length - 1];
  }
  return [...SPEEDS].reverse().find((s) => s < speed - EPSILON) ?? SPEEDS[0];
}

/** The next speed for a click: up, wrapping around to the slowest. */
function cycleSpeed(speed: number): number {
  return SPEEDS.find((s) => s > speed + EPSILON) ?? SPEEDS[0];
}

function formatSpeed(speed: number): string {
  return `${Number(speed.toFixed(2))}x`;
}

function formatTime(seconds: number): string {
  const whole = Math.max(0, Math.round(seconds));
  return `${Math.floor(whole / 60)}:${String(whole % 60).padStart(2, "0")}`;
}

function fraction(part: number, total: number): number {
  return total > 0 ? Math.min(1, Math.max(0, part / total)) : 0;
}

/** The three layers: played, generated but not played, and the rest. */
function ProgressLayers({
  played,
  buffered,
}: {
  played: number;
  buffered: number;
}) {
  return (
    <>
      <span
        className="layer buffered"
        style={{ width: `${Math.max(played, buffered) * 100}%` }}
      />
      <span className="layer played" style={{ width: `${played * 100}%` }} />
    </>
  );
}

export default function SpeakingOverlay() {
  const { t } = useTranslation();
  const [visible, setVisible] = useState(false);
  const [state, setState] = useState<OverlayState>("processing");
  const [text, setText] = useState("");
  const [paused, setPaused] = useState(false);
  const [speed, setSpeed] = useState(1);
  const [source, setSource] = useState<string | null>(null);
  const [progress, setProgress] = useState<Progress | null>(null);
  const [expanded, setExpanded] = useState(false);
  const [pinned, setPinned] = useState(false);
  const [dragFraction, setDragFraction] = useState<number | null>(null);
  const hovering = useRef(false);
  // The latest speed, so quick key presses and wheel steps build on each other.
  const speedRef = useRef(1);
  const collapseTimer = useRef<number>();
  const shrinkTimer = useRef<number>();

  const clearTimers = () => {
    window.clearTimeout(collapseTimer.current);
    window.clearTimeout(shrinkTimer.current);
  };

  const collapse = useCallback(() => {
    clearTimers();
    setExpanded(false);
    // Shrink the window once the panel has collapsed into the pill.
    shrinkTimer.current = window.setTimeout(
      () => commands.setOverlayExpanded(false),
      RESIZE_TRANSITION_MS,
    );
  }, []);

  useEffect(() => {
    const listeners: Promise<UnlistenFn>[] = [
      listen<ShowPayload>("show-overlay", ({ payload }) => {
        setState(payload.state);
        // A new reading, or the "Nothing selected" notice: start clean.
        if (payload.state !== "speaking") {
          clearTimers();
          setPaused(false);
          setProgress(null);
          setExpanded(false);
          setPinned(false);
          setSpeed(payload.speed);
          speedRef.current = payload.speed;
          setSource(payload.source);
        } else if (payload.text) {
          setText(payload.text);
        }
        setVisible(true);
      }),
      listen("hide-overlay", () => {
        clearTimers();
        setVisible(false);
        setExpanded(false);
        setPinned(false);
        setDragFraction(null);
      }),
      listen<string>("overlay-text", ({ payload }) => setText(payload)),
      listen<boolean>("tts-pause-state", ({ payload }) => setPaused(payload)),
      listen<Progress>("overlay-progress", ({ payload }) => {
        setProgress(payload);
        setPaused(payload.paused);
        setSpeed(payload.speed);
        speedRef.current = payload.speed;
      }),
    ];
    return () => {
      clearTimers();
      listeners.forEach((listener) => listener.then((unlisten) => unlisten()));
    };
  }, []);

  const speaking = state === "speaking";
  // A short notice that there was no selection to read: no controls.
  const nothingSelected = state === "nothing-selected";
  const preparing =
    !nothingSelected && (!speaking || (progress?.preparing ?? false));

  const togglePause = useCallback(async () => {
    const result = await commands.toggleTtsPause();
    if (result.status === "ok") setPaused(result.data);
  }, []);

  const skip = useCallback((delta: number) => {
    commands.skipTtsSentence(delta);
  }, []);

  const changeSpeed = useCallback((next: number) => {
    speedRef.current = next;
    setSpeed(next);
    commands.changeTtsSpeedSetting(next);
  }, []);

  const expand = () => {
    clearTimers();
    if (!expanded) {
      commands.setOverlayExpanded(true);
      setExpanded(true);
    }
  };

  const onMouseEnter = () => {
    hovering.current = true;
    if (speaking && visible) expand();
    else clearTimers();
  };

  const onMouseLeave = () => {
    hovering.current = false;
    if (expanded && !pinned) {
      clearTimers();
      collapseTimer.current = window.setTimeout(collapse, COLLAPSE_DELAY_MS);
    }
  };

  const togglePin = () => {
    const next = !pinned;
    setPinned(next);
    if (!next && !hovering.current) {
      collapseTimer.current = window.setTimeout(collapse, COLLAPSE_DELAY_MS);
    }
  };

  // Keyboard shortcuts while expanded. They reach the overlay once the
  // panel was clicked, which gives it focus (see focus_overlay).
  useEffect(() => {
    if (!expanded) return;
    const onKeyDown = (event: KeyboardEvent) => {
      switch (event.key) {
        case " ":
          togglePause();
          break;
        case "ArrowLeft":
          skip(-1);
          break;
        case "ArrowRight":
          skip(1);
          break;
        case "+":
        case "=":
          changeSpeed(stepSpeed(speedRef.current, 1));
          break;
        case "-":
        case "_":
          changeSpeed(stepSpeed(speedRef.current, -1));
          break;
        default:
          return;
      }
      event.preventDefault();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [expanded, togglePause, skip, changeSpeed]);

  const total = progress?.total ?? 0;
  const played = fraction(progress?.played ?? 0, total);
  const buffered = fraction(progress?.buffered ?? 0, total);
  const shownPlayed = dragFraction ?? played;

  const seekFraction = (event: ReactPointerEvent<HTMLDivElement>) => {
    const rect = event.currentTarget.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
  };

  const onSeekDown = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (!progress) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    setDragFraction(seekFraction(event));
  };

  const onSeekMove = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (dragFraction !== null) setDragFraction(seekFraction(event));
  };

  const onSeekUp = (event: ReactPointerEvent<HTMLDivElement>) => {
    if (dragFraction === null) return;
    commands.seekTtsPlayback(seekFraction(event) * total);
    setDragFraction(null);
  };

  const onChipWheel = (event: ReactWheelEvent) => {
    if (event.deltaY !== 0)
      changeSpeed(stepSpeed(speedRef.current, event.deltaY < 0 ? 1 : -1));
  };

  const pauseLabel = paused ? t("overlay.resume") : t("overlay.pause");
  const pinLabel = pinned ? t("overlay.unpin") : t("overlay.pin");
  const speedLabel = t("overlay.speed", { speed: formatSpeed(speed) });
  const pauseIcon = (size: number) =>
    paused ? (
      <Play size={size} fill="currentColor" strokeWidth={0} />
    ) : (
      <Pause size={size} fill="currentColor" strokeWidth={0} />
    );

  return (
    <div
      className="overlay"
      data-visible={visible}
      data-state={state}
      data-paused={paused}
      data-expanded={expanded}
      onMouseEnter={onMouseEnter}
      onMouseLeave={onMouseLeave}
    >
      <div className="pill" aria-hidden={expanded}>
        <PixelParrot />
        <p
          className="overlay-text"
          data-dim={preparing || paused || nothingSelected}
        >
          {nothingSelected
            ? t("overlay.nothingSelected")
            : preparing
              ? t("overlay.processing")
              : text}
        </p>
        {preparing && (
          <span className="speed-chip small">{formatSpeed(speed)}</span>
        )}
        <div className="controls" hidden={nothingSelected}>
          <button
            type="button"
            className="control"
            onClick={togglePause}
            disabled={!speaking}
            title={pauseLabel}
            aria-label={pauseLabel}
            tabIndex={expanded ? -1 : 0}
          >
            {pauseIcon(16)}
          </button>
          <button
            type="button"
            className="control"
            onClick={() => commands.cancelOperation()}
            title={t("overlay.stop")}
            aria-label={t("overlay.stop")}
            tabIndex={expanded ? -1 : 0}
          >
            <X size={16} />
          </button>
        </div>
        {progress && (
          <div className="progress-line">
            <ProgressLayers played={played} buffered={buffered} />
          </div>
        )}
      </div>

      <div
        className="panel"
        aria-hidden={!expanded}
        onPointerDown={() => commands.focusOverlay()}
      >
        <div className="panel-header">
          <PixelParrot small />
          <span className="sentence-count">
            {progress &&
              t("overlay.sentence", {
                current: progress.piece + 1,
                total: progress.pieces,
              })}
            {progress && source && ` \u00b7 ${source}`}
          </span>
          <button
            type="button"
            className="control"
            data-active={pinned}
            onClick={togglePin}
            title={pinLabel}
            aria-label={pinLabel}
            aria-pressed={pinned}
          >
            <Pin size={16} />
          </button>
          <button
            type="button"
            className="control"
            onClick={() => commands.cancelOperation()}
            title={t("overlay.stop")}
            aria-label={t("overlay.stop")}
          >
            <X size={16} />
          </button>
        </div>

        <p className="panel-caption" data-dim={preparing || paused}>
          {preparing ? t("overlay.processing") : text}
        </p>

        <div className="seek-row">
          <span className="time">{formatTime(shownPlayed * total)}</span>
          <div
            className="seek-bar"
            role="slider"
            aria-label={t("overlay.seek")}
            aria-valuemin={0}
            aria-valuemax={Math.round(total)}
            aria-valuenow={Math.round(shownPlayed * total)}
            onPointerDown={onSeekDown}
            onPointerMove={onSeekMove}
            onPointerUp={onSeekUp}
            onPointerCancel={() => setDragFraction(null)}
          >
            <div className="seek-track">
              <ProgressLayers played={shownPlayed} buffered={buffered} />
            </div>
            <span
              className="seek-thumb"
              style={{ left: `${shownPlayed * 100}%` }}
            />
          </div>
          <span className="time">
            -{formatTime(total - shownPlayed * total)}
          </span>
        </div>

        <div className="transport">
          <button
            type="button"
            className="control skip"
            onClick={() => skip(-1)}
            title={t("overlay.previous")}
            aria-label={t("overlay.previous")}
          >
            <SkipBack size={20} />
          </button>
          <button
            type="button"
            className="play"
            onClick={togglePause}
            title={pauseLabel}
            aria-label={pauseLabel}
          >
            {pauseIcon(20)}
          </button>
          <button
            type="button"
            className="control skip"
            onClick={() => skip(1)}
            title={t("overlay.next")}
            aria-label={t("overlay.next")}
          >
            <SkipForward size={20} />
          </button>
          <button
            type="button"
            className="speed-chip"
            onClick={() => changeSpeed(cycleSpeed(speedRef.current))}
            onWheel={onChipWheel}
            title={speedLabel}
            aria-label={speedLabel}
          >
            {formatSpeed(speed)}
          </button>
        </div>
      </div>
    </div>
  );
}
