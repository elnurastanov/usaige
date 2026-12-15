// Shared by the providers window (app.js) and the tray popover (popover.js).
// The DOM is built with createElement only (no innerHTML): provider text is never parsed as markup.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

/** Simple Icons (CC0) logos, same as the macOS app. */
const LOGOS = {
  anthropic: "M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z",
  cursor: "M11.503.131 1.891 5.678a.84.84 0 0 0-.42.726v11.188c0 .3.162.575.42.724l9.609 5.55a1 1 0 0 0 .998 0l9.61-5.55a.84.84 0 0 0 .42-.724V6.404a.84.84 0 0 0-.42-.726L12.497.131a1.01 1.01 0 0 0-.996 0M2.657 6.338h18.55c.263 0 .43.287.297.515L12.23 22.918c-.062.107-.229.064-.229-.06V12.335a.59.59 0 0 0-.295-.51l-9.11-5.257c-.109-.063-.064-.23.061-.23",
};

// MARK: - DOM helpers

function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === "class") el.className = value;
    else if (key.startsWith("on")) el.addEventListener(key.slice(2), value);
    else el.setAttribute(key, value === true ? "" : value);
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return el;
}

const SVG_NS = "http://www.w3.org/2000/svg";
function svg(viewBox, ...shapes) {
  const el = document.createElementNS(SVG_NS, "svg");
  el.setAttribute("viewBox", viewBox);
  el.setAttribute("aria-hidden", "true");
  for (const [tag, attrs] of shapes) {
    const shape = document.createElementNS(SVG_NS, tag);
    for (const [k, v] of Object.entries(attrs)) shape.setAttribute(k, v);
    el.append(shape);
  }
  return el;
}

const icons = {
  star: () => svg("0 0 24 24", ["path", { d: "M12 3.5l2.6 5.3 5.9.9-4.25 4.1 1 5.8L12 16.9l-5.25 2.7 1-5.8L3.5 9.7l5.9-.9z" }]),
  chevron: () => svg("0 0 24 24", ["path", { d: "M6 9l6 6 6-6" }]),
  warning: () => svg("0 0 24 24", ["path", { d: "M12 3.5 2.5 20h19z" }], ["path", { d: "M12 10v4.5" }], ["path", { d: "M12 17.5v.01" }]),
  logo: (id) => svg("0 0 24 24", ["path", { d: LOGOS[id] }]),
};

// MARK: - Formatting (SPEC §3.4)

function percent(value) {
  return value < 10 && Math.round(value) !== value ? `${value.toFixed(1)}%` : `${Math.round(value)}%`;
}

function amount(value, unit) {
  if (unit === "cents") {
    const dollars = value / 100;
    return dollars.toLocaleString("en-US", {
      style: "currency",
      currency: "USD",
      minimumFractionDigits: dollars >= 100 ? 0 : 2,
      maximumFractionDigits: dollars >= 100 ? 0 : 2,
    });
  }
  if (unit === "requests") return String(Math.round(value));
  return percent(value);
}

/** "4h 12m", "2d 5h", "now". */
function countdown(resetsAt) {
  const seconds = Math.floor(resetsAt - Date.now() / 1000);
  if (seconds <= 0) return "now";
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (days > 0) return `${days}d ${hours}h`;
  if (hours > 0) return `${hours}h ${minutes}m`;
  return `${Math.max(minutes, 1)}m`;
}

function detail(meter) {
  const parts = [];
  if (meter.used != null && meter.unit !== "percent") {
    parts.push(meter.limit != null
      ? `${amount(meter.used, meter.unit)} of ${amount(meter.limit, meter.unit)}`
      : `${amount(meter.used, meter.unit)} used`);
  }
  if (meter.resetsAt != null) parts.push(`resets in ${countdown(meter.resetsAt)}`);
  return parts.join(" · ");
}

const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
function lastUpdated(s) {
  if (!s.providers.some((p) => p.connected)) return "Connect a provider to see its usage.";
  if (s.lastRefresh == null) return "Not updated yet · refreshes every 5 min";
  const ago = Math.max(0, Date.now() / 1000 - s.lastRefresh);
  let text;
  if (ago < 60) text = "just now";
  else if (ago < 3600) text = relative.format(-Math.floor(ago / 60), "minute");
  else if (ago < 86400) text = relative.format(-Math.floor(ago / 3600), "hour");
  else text = relative.format(-Math.floor(ago / 86400), "day");
  return `Usage updated ${text} · refreshes every 5 min`;
}

/** Colour class for a meter: brand colour, red at ≥ 90 %, grey when unknown. */
function level(value) {
  if (value == null) return "unknown";
  return value >= 90 ? "high" : "";
}

function primaryMeter(usage) {
  return usage.meters.find((m) => m.usedPercent != null) ?? usage.meters[0] ?? null;
}

// MARK: - Shared views

function meterRow(meter) {
  const value = meter.usedPercent != null
    ? percent(meter.usedPercent)
    : meter.used != null ? amount(meter.used, meter.unit) : "–";
  const bar = meter.usedPercent != null
    ? h("div", { class: "bar" }, h("div", { class: "bar-fill" }))
    : null;
  if (bar) bar.firstChild.style.width = `${Math.min(Math.max(meter.usedPercent, 0), 100)}%`;
  const text = detail(meter);
  return h("div", { class: `meter ${level(meter.usedPercent)}` },
    h("div", { class: "meter-top" },
      h("span", { class: "meter-label" }, meter.label),
      h("span", { class: "meter-value" }, value)),
    bar,
    text ? h("span", { class: "muted" }, text) : null);
}
