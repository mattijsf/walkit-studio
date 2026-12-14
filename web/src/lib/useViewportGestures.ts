// SPDX-License-Identifier: GPL-3.0-or-later

import { useEffect, useRef, useState } from "react";

interface GestureOptions {
  minZoom: number;
  maxZoom: number;
  zoom: number;
  setZoom: React.Dispatch<React.SetStateAction<number>>;
  pan: { x: number; y: number };
  setPan: React.Dispatch<React.SetStateAction<{ x: number; y: number }>>;
  allowWheelPan?: boolean;
}

interface SafariGestureEvent extends UIEvent {
  scale: number;
  clientX: number;
  clientY: number;
}

function clampZoom(v: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, Math.round(v * 100) / 100));
}

/**
 * Figma-grade viewport pan & pinch-to-zoom hook.
 * Uses a state callback ref so listeners always attach even when the viewport
 * mounts conditionally after async/state loading.
 * Supports:
 * - Trackpad pinch (`wheel` with `ctrlKey` / `metaKey`) with cursor-anchored zoom
 * - Safari trackpad `gesturestart` / `gesturechange` / `gestureend`
 * - Touch 2-finger pinch-to-zoom + 2-finger pan
 * - 2-finger trackpad scroll pan
 */
export function useViewportGestures({
  minZoom,
  maxZoom,
  zoom,
  setZoom,
  pan,
  setPan,
  allowWheelPan = true,
}: GestureOptions) {
  const [el, setEl] = useState<HTMLDivElement | null>(null);
  const stateRef = useRef({ zoom, pan, minZoom, maxZoom, allowWheelPan });
  stateRef.current = { zoom, pan, minZoom, maxZoom, allowWheelPan };

  useEffect(() => {
    if (!el) return;

    const applyZoomAroundPoint = (nextZoomRaw: number, clientX: number, clientY: number) => {
      const { zoom: oldZoom, pan: oldPan, minZoom: mn, maxZoom: mx } = stateRef.current;
      const nextZoom = clampZoom(nextZoomRaw, mn, mx);
      if (nextZoom === oldZoom) return;
      const rect = el.getBoundingClientRect();
      // Point relative to viewport center (since our canvas is flex-centered + translated by pan)
      const cx = clientX - (rect.left + rect.width / 2);
      const cy = clientY - (rect.top + rect.height / 2);
      const ratio = nextZoom / oldZoom;
      const nextPan = {
        x: cx - (cx - oldPan.x) * ratio,
        y: cy - (cy - oldPan.y) * ratio,
      };
      stateRef.current.zoom = nextZoom;
      stateRef.current.pan = nextPan;
      setZoom(nextZoom);
      setPan(nextPan);
    };

    const onWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        // Smooth proportional zoom for trackpad pinch (small deltaY) AND crisp steps for mouse wheel
        let delta = e.deltaY;
        if (e.deltaMode === 1) delta *= 16;
        else if (e.deltaMode === 2) delta *= 100;
        const clamped = Math.max(-60, Math.min(60, delta));
        const factor = Math.exp(-clamped * 0.01);
        applyZoomAroundPoint(stateRef.current.zoom * factor, e.clientX, e.clientY);
      } else if (stateRef.current.allowWheelPan) {
        e.preventDefault();
        const nextPan = {
          x: stateRef.current.pan.x - e.deltaX,
          y: stateRef.current.pan.y - e.deltaY,
        };
        stateRef.current.pan = nextPan;
        setPan(nextPan);
      }
    };

    // Safari trackpad native gesture events
    let safariBaseZoom = 1;
    const onGestureStart = (ev: Event) => {
      const e = ev as SafariGestureEvent;
      e.preventDefault();
      safariBaseZoom = stateRef.current.zoom;
    };
    const onGestureChange = (ev: Event) => {
      const e = ev as SafariGestureEvent;
      e.preventDefault();
      if (typeof e.scale === "number" && e.scale > 0) {
        applyZoomAroundPoint(safariBaseZoom * e.scale, e.clientX || 0, e.clientY || 0);
      }
    };
    const onGestureEnd = (ev: Event) => {
      ev.preventDefault();
    };

    // Touchscreen 2-finger pinch + pan
    let touchPinch: {
      dist: number;
      midX: number;
      midY: number;
      startZoom: number;
    } | null = null;

    const getTouchMetrics = (touches: TouchList) => {
      const a = touches[0];
      const b = touches[1];
      const dx = b.clientX - a.clientX;
      const dy = b.clientY - a.clientY;
      return {
        dist: Math.hypot(dx, dy) || 1,
        midX: (a.clientX + b.clientX) / 2,
        midY: (a.clientY + b.clientY) / 2,
      };
    };

    const onTouchStart = (e: TouchEvent) => {
      if (e.touches.length === 2) {
        e.preventDefault();
        const m = getTouchMetrics(e.touches);
        touchPinch = {
          dist: m.dist,
          midX: m.midX,
          midY: m.midY,
          startZoom: stateRef.current.zoom,
        };
      }
    };

    const onTouchMove = (e: TouchEvent) => {
      if (e.touches.length === 2 && touchPinch) {
        e.preventDefault();
        const m = getTouchMetrics(e.touches);
        const dx = m.midX - touchPinch.midX;
        const dy = m.midY - touchPinch.midY;
        if (dx !== 0 || dy !== 0) {
          const movedPan = {
            x: stateRef.current.pan.x + dx,
            y: stateRef.current.pan.y + dy,
          };
          stateRef.current.pan = movedPan;
          setPan(movedPan);
          touchPinch.midX = m.midX;
          touchPinch.midY = m.midY;
        }
        const scale = m.dist / touchPinch.dist;
        applyZoomAroundPoint(touchPinch.startZoom * scale, m.midX, m.midY);
      }
    };

    const onTouchEnd = (e: TouchEvent) => {
      if (e.touches.length < 2) {
        touchPinch = null;
      }
    };

    el.addEventListener("wheel", onWheel, { passive: false });
    el.addEventListener("gesturestart", onGestureStart, { passive: false } as AddEventListenerOptions);
    el.addEventListener("gesturechange", onGestureChange, { passive: false } as AddEventListenerOptions);
    el.addEventListener("gestureend", onGestureEnd, { passive: false } as AddEventListenerOptions);
    el.addEventListener("touchstart", onTouchStart, { passive: false });
    el.addEventListener("touchmove", onTouchMove, { passive: false });
    el.addEventListener("touchend", onTouchEnd);
    el.addEventListener("touchcancel", onTouchEnd);

    return () => {
      el.removeEventListener("wheel", onWheel);
      el.removeEventListener("gesturestart", onGestureStart);
      el.removeEventListener("gesturechange", onGestureChange);
      el.removeEventListener("gestureend", onGestureEnd);
      el.removeEventListener("touchstart", onTouchStart);
      el.removeEventListener("touchmove", onTouchMove);
      el.removeEventListener("touchend", onTouchEnd);
      el.removeEventListener("touchcancel", onTouchEnd);
    };
  }, [el, setZoom, setPan]);

  return { viewportEl: el, setViewportRef: setEl };
}
