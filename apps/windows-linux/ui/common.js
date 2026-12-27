// Shared by the providers window (app.js) and the tray popover (popover.js).
// The DOM is built with createElement only (no innerHTML): provider text is never parsed as markup.
"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

/** Simple Icons logos (CC0; the Copilot mark and the xAI mark from Lobe Icons under MIT), same as the macOS app.
 *  Higgsfield has no public logo set: a plain "H" stands in. */
const LOGOS = {
  anthropic: "M17.3041 3.541h-3.6718l6.696 16.918H24Zm-10.6082 0L0 20.459h3.7442l1.3693-3.5527h7.0052l1.3693 3.5528h3.7442L10.5363 3.5409Zm-.3712 10.2232 2.2914-5.9456 2.2914 5.9456Z",
  cursor: "M11.503.131 1.891 5.678a.84.84 0 0 0-.42.726v11.188c0 .3.162.575.42.724l9.609 5.55a1 1 0 0 0 .998 0l9.61-5.55a.84.84 0 0 0 .42-.724V6.404a.84.84 0 0 0-.42-.726L12.497.131a1.01 1.01 0 0 0-.996 0M2.657 6.338h18.55c.263 0 .43.287.297.515L12.23 22.918c-.062.107-.229.064-.229-.06V12.335a.59.59 0 0 0-.295-.51l-9.11-5.257c-.109-.063-.064-.23.061-.23",
  openai: "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z",
  copilot: "M23.922 16.997C23.061 18.492 18.063 22.02 12 22.02 5.937 22.02.939 18.492.078 16.997A.641.641 0 0 1 0 16.741v-2.869a.883.883 0 0 1 .053-.22c.372-.935 1.347-2.292 2.605-2.656.167-.429.414-1.055.644-1.517a10.098 10.098 0 0 1-.052-1.086c0-1.331.282-2.499 1.132-3.368.397-.406.89-.717 1.474-.952C7.255 2.937 9.248 1.98 11.978 1.98c2.731 0 4.767.957 6.166 2.093.584.235 1.077.546 1.474.952.85.869 1.132 2.037 1.132 3.368 0 .368-.014.733-.052 1.086.23.462.477 1.088.644 1.517 1.258.364 2.233 1.721 2.605 2.656a.841.841 0 0 1 .053.22v2.869a.641.641 0 0 1-.078.256Zm-11.75-5.992h-.344a4.359 4.359 0 0 1-.355.508c-.77.947-1.918 1.492-3.508 1.492-1.725 0-2.989-.359-3.782-1.259a2.137 2.137 0 0 1-.085-.104L4 11.746v6.585c1.435.779 4.514 2.179 8 2.179 3.486 0 6.565-1.4 8-2.179v-6.585l-.098-.104s-.033.045-.085.104c-.793.9-2.057 1.259-3.782 1.259-1.59 0-2.738-.545-3.508-1.492a4.359 4.359 0 0 1-.355-.508Zm2.328 3.25c.549 0 1 .451 1 1v2c0 .549-.451 1-1 1-.549 0-1-.451-1-1v-2c0-.549.451-1 1-1Zm-5 0c.549 0 1 .451 1 1v2c0 .549-.451 1-1 1-.549 0-1-.451-1-1v-2c0-.549.451-1 1-1Zm3.313-6.185c.136 1.057.403 1.913.878 2.497.442.544 1.134.938 2.344.938 1.573 0 2.292-.337 2.657-.751.384-.435.558-1.15.558-2.361 0-1.14-.243-1.847-.705-2.319-.477-.488-1.319-.862-2.824-1.025-1.487-.161-2.192.138-2.533.529-.269.307-.437.808-.438 1.578v.021c0 .265.021.562.063.893Zm-1.626 0c.042-.331.063-.628.063-.894v-.02c-.001-.77-.169-1.271-.438-1.578-.341-.391-1.046-.69-2.533-.529-1.505.163-2.347.537-2.824 1.025-.462.472-.705 1.179-.705 2.319 0 1.211.175 1.926.558 2.361.365.414 1.084.751 2.657.751 1.21 0 1.902-.394 2.344-.938.475-.584.742-1.44.878-2.497Z",
  gemini: "M11.04 19.32Q12 21.51 12 24q0-2.49.93-4.68.96-2.19 2.58-3.81t3.81-2.55Q21.51 12 24 12q-2.49 0-4.68-.93a12.3 12.3 0 0 1-3.81-2.58 12.3 12.3 0 0 1-2.58-3.81Q12 2.49 12 0q0 2.49-.96 4.68-.93 2.19-2.55 3.81a12.3 12.3 0 0 1-3.81 2.58Q2.49 12 0 12q2.49 0 4.68.96 2.19.93 3.81 2.55t2.55 3.81",
  deepseek: "M23.748 4.651c-.254-.124-.364.113-.512.233-.051.04-.094.09-.137.137-.372.397-.806.657-1.373.626-.829-.046-1.537.214-2.163.848-.133-.782-.575-1.248-1.247-1.548-.352-.155-.708-.311-.955-.65-.172-.24-.219-.509-.305-.774-.055-.16-.11-.323-.293-.35-.2-.031-.278.136-.356.276-.313.572-.434 1.202-.422 1.84.027 1.436.633 2.58 1.838 3.393.137.094.172.187.129.323-.082.28-.18.553-.266.833-.055.179-.137.218-.328.14a5.5 5.5 0 0 1-1.737-1.179c-.857-.828-1.631-1.743-2.597-2.46a12 12 0 0 0-.689-.47c-.985-.957.13-1.743.387-1.836.27-.098.094-.433-.778-.428-.872.003-1.67.295-2.687.685a3 3 0 0 1-.465.136 9.6 9.6 0 0 0-2.883-.101c-1.885.21-3.39 1.1-4.497 2.622C.082 8.776-.231 10.854.152 13.02c.403 2.284 1.568 4.175 3.36 5.653 1.857 1.533 3.997 2.284 6.438 2.14 1.482-.085 3.132-.284 4.994-1.86.47.234.962.328 1.78.398.629.058 1.235-.031 1.705-.129.735-.155.684-.836.418-.961-2.155-1.004-1.682-.595-2.112-.926 1.095-1.295 2.768-3.598 3.284-6.733.05-.346.115-.834.108-1.114-.004-.171.035-.238.23-.257a4.2 4.2 0 0 0 1.545-.475c1.397-.763 1.96-2.016 2.093-3.517.02-.23-.004-.467-.247-.588M11.58 18.168c-2.088-1.642-3.101-2.183-3.52-2.16-.39.024-.32.472-.234.763.09.288.207.487.371.74.114.167.192.416-.113.603-.673.416-1.842-.14-1.897-.168-1.361-.801-2.5-1.86-3.301-3.306-.775-1.393-1.225-2.888-1.299-4.482-.02-.385.094-.522.477-.592a4.7 4.7 0 0 1 1.53-.038c2.131.311 3.946 1.264 5.467 2.774.868.86 1.525 1.887 2.202 2.89.72 1.066 1.494 2.082 2.48 2.915.348.291.626.513.892.677-.802.09-2.14.109-3.055-.615zm1.001-6.44a.306.306 0 0 1 .415-.287.3.3 0 0 1 .113.074.3.3 0 0 1 .086.214c0 .17-.136.307-.308.307a.303.303 0 0 1-.306-.307m3.11 1.596c-.2.081-.4.151-.591.16a1.25 1.25 0 0 1-.798-.254c-.274-.23-.47-.358-.551-.758a1.7 1.7 0 0 1 .015-.588c.07-.327-.007-.537-.238-.727-.188-.156-.426-.199-.689-.199a.6.6 0 0 1-.254-.078.253.253 0 0 1-.114-.358 1 1 0 0 1 .192-.21c.356-.202.767-.136 1.146.016.352.144.618.408 1.001.782.392.451.462.576.685.915.176.264.336.536.446.848.066.194-.02.353-.25.45",
  xai: "M6.469 8.776L16.512 23h-4.464L2.005 8.776H6.47zm-.004 7.9l2.233 3.164L6.467 23H2l4.465-6.324zM22 2.582V23h-3.659V7.764L22 2.582zM22 1l-9.952 14.095-2.233-3.163L17.533 1H22z",
  elevenlabs: "M4.6035 0v24h4.9317V0zm9.8613 0v24h4.9317V0z",
  higgsfield: "M6 2h12a4 4 0 0 1 4 4v12a4 4 0 0 1-4 4H6a4 4 0 0 1-4-4V6a4 4 0 0 1 4-4zM7 6v12h2.5v-4.75h5V18H17V6h-2.5v4.75h-5V6z",
  openrouter: "M16.778 1.844v1.919q-.569-.026-1.138-.032-.708-.008-1.415.037c-1.93.126-4.023.728-6.149 2.237-2.911 2.066-2.731 1.95-4.14 2.75-.396.223-1.342.574-2.185.798-.841.225-1.753.333-1.751.333v4.229s.768.108 1.61.333c.842.224 1.789.575 2.185.799 1.41.798 1.228.683 4.14 2.75 2.126 1.509 4.22 2.11 6.148 2.236.88.058 1.716.041 2.555.005v1.918l7.222-4.168-7.222-4.17v2.176c-.86.038-1.611.065-2.278.021-1.364-.09-2.417-.357-3.979-1.465-2.244-1.593-2.866-2.027-3.68-2.508.889-.518 1.449-.906 3.822-2.59 1.56-1.109 2.614-1.377 3.978-1.466.667-.044 1.418-.017 2.278.02v2.176L24 6.014Z",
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
  for (const child of children.flat(Infinity)) {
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

/** Providers that share a logo. */
const LOGO_OF = { codex: "openai", openai_api: "openai", claude_api: "anthropic" };

const icons = {
  star: () => svg("0 0 24 24", ["path", { d: "M12 3.5l2.6 5.3 5.9.9-4.25 4.1 1 5.8L12 16.9l-5.25 2.7 1-5.8L3.5 9.7l5.9-.9z" }]),
  chevron: () => svg("0 0 24 24", ["path", { d: "M6 9l6 6 6-6" }]),
  warning: () => svg("0 0 24 24", ["path", { d: "M12 3.5 2.5 20h19z" }], ["path", { d: "M12 10v4.5" }], ["path", { d: "M12 17.5v.01" }]),
  logo: (id) => svg("0 0 24 24", ["path", { d: LOGOS[LOGO_OF[id] ?? id] }]),
  bell: () => svg("0 0 24 24", ["path", { d: "M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z" }], ["path", { d: "M10 20.5a2 2 0 0 0 4 0" }]),
  sound: () => svg("0 0 24 24", ["path", { d: "M4 9.5h3.5L12 5.5v13l-4.5-4H4z" }], ["path", { d: "M15.5 9a4 4 0 0 1 0 6" }], ["path", { d: "M18 6.5a7.5 7.5 0 0 1 0 11" }]),
};

// MARK: - Formatting (SPEC §3.4)

function percent(value) {
  return value < 10 && Math.round(value) !== value ? `${value.toFixed(1)}%` : `${Math.round(value)}%`;
}

function amount(value, unit) {
  if (unit === "cents" || unit === "balance") {
    const dollars = value / 100;
    return dollars.toLocaleString("en-US", {
      style: "currency",
      currency: "USD",
      minimumFractionDigits: dollars >= 100 ? 0 : 2,
      maximumFractionDigits: dollars >= 100 ? 0 : 2,
    });
  }
  if (unit === "requests") return Math.round(value).toLocaleString("en-US");
  return percent(value);
}

/** In a ring: "$42", "$7.35", "$1.2k". */
function shortDollars(cents) {
  const d = cents / 100;
  if (d >= 10000) return `$${Math.round(d / 1000)}k`;
  if (d >= 1000) return `$${(d / 1000).toFixed(1)}k`;
  if (d >= 10) return `$${Math.round(d)}`;
  return `$${d.toFixed(2)}`;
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
      : meter.unit === "cents" ? `${amount(meter.used, meter.unit)} spent`
        : meter.unit === "balance" ? `${amount(meter.used, meter.unit)} left` : `${amount(meter.used, meter.unit)} used`);
  }
  if (meter.resetsAt != null) parts.push(`resets in ${countdown(meter.resetsAt)}`);
  return parts.join(" · ");
}

const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
function ago(seconds) {
  const past = Math.max(0, Date.now() / 1000 - seconds);
  if (past < 60) return "just now";
  if (past < 3600) return relative.format(-Math.floor(past / 60), "minute");
  if (past < 86400) return relative.format(-Math.floor(past / 3600), "hour");
  return relative.format(-Math.floor(past / 86400), "day");
}

/** "Check for updates" while no newer release is known: the result, and when the last check worked. */
function updateStatus(s) {
  const { checking, lastCheck, problem, manual } = s.updateCheck;
  const last = lastCheck == null ? "" : ` · last checked ${ago(lastCheck)}`;
  if (checking) return "Asking GitHub for the latest release…";
  if (problem) return problem + last;
  if (!s.checkUpdates && !manual) return `Automatic checks are off${last}`;
  if (lastCheck == null) return "Checks every hour";
  return `Up to date · checked ${ago(lastCheck)}`;
}

/** Share of the update that is downloaded, 0…100; null while the size isn't known. */
function updatePercent(stage) {
  return stage.total ? Math.floor((stage.done / stage.total) * 100) : null;
}

function megabytes(bytes) {
  return (bytes / 1e6).toFixed(1);
}

/** A newer release (`state.update`): what its button says and runs (no command: disabled), the status in the window
    (`error`: amber) with its link to the release page, and the shorter line in the popover. */
function updateCopy({ version, stage, needsPassword }) {
  const news = "What's new";
  const releasePage = "Open release page";
  switch (stage.kind) {
    case "page":
      return { button: releasePage, command: "open_update", status: `${version} is available · this copy can't update itself`, line: `Usaige ${version} is available` };
    case "downloading": {
      const percent = updatePercent(stage);
      return {
        button: percent == null ? "Downloading" : `Downloading ${percent}%`,
        status: `Downloading ${version}` + (stage.total ? ` · ${megabytes(stage.done)} of ${megabytes(stage.total)} MB` : ""),
        line: `Downloading ${version}`,
      };
    }
    case "ready":
      return needsPassword
        ? { button: "Install and restart", short: "Install", command: "install_update", status: `${version} is ready · your system will ask for your password`, line: `Usaige ${version} is ready` }
        : { button: "Restart to update", short: "Restart", command: "install_update", status: `${version} is ready`, link: news, line: `Usaige ${version} is ready` };
    case "installing":
      return { button: "Installing", status: `Installing ${version}…`, line: `Installing ${version}…` };
    case "failed": {
      const failed = { button: "Try again", command: "download_update", link: releasePage, error: true };
      if (stage.problem === "unsafe") {
        return { ...failed, status: "Failed the safety check, so it was deleted", line: "Update failed the safety check" };
      }
      if (stage.problem === "notInstalled") {
        return { ...failed, status: `Couldn't install ${version}. You still have ${state.version}`, line: `Couldn't install ${version}` };
      }
      return { ...failed, status: "Download stopped", line: "Download stopped" };
    }
    default:
      return { button: "Update now", command: "download_update", status: `${version} is available`, link: news, line: `Usaige ${version} is available` };
  }
}

/** Runs the command of the update button as it is now. */
function runUpdate() {
  const command = state?.update && updateCopy(state.update).command;
  if (command) invoke(command);
}

/** Keeps the percentage moving without drawing everything else again. */
function listenToDownload(draw) {
  listen("update-progress", (event) => {
    if (state?.update?.stage.kind !== "downloading") return;
    state.update.stage = event.payload;
    draw();
  });
}

function lastUpdated(s) {
  if (!s.providers.some((p) => p.connected)) return "Connect a provider to see its usage.";
  if (s.lastRefresh == null) return "Not updated yet · refreshes every 5 min";
  return `Usage updated ${ago(s.lastRefresh)} · refreshes every 5 min`;
}

/** Colour class for a meter (SPEC §3.5): brand colour, amber at ≥ 80 %, red at ≥ 95 %, grey when unknown. */
function level(value) {
  if (value == null) return "unknown";
  if (value >= 95) return "high";
  return value >= 80 ? "warn" : "";
}

/** Pay-as-you-go providers lead with money spent; plans lead with the meter that matters most. */
const PAY_AS_YOU_GO = new Set(["openrouter", "claude_api", "openai_api", "deepseek", "xai", "higgsfield"]);

/** Automatic: the meter that matters most. */
function automaticMeter(usage) {
  if (PAY_AS_YOU_GO.has(usage.provider)) return usage.meters[0] ?? null;
  return usage.meters.find((m) => m.usedPercent != null) ?? usage.meters[0] ?? null;
}

/** The meter the user chose as the main one; null on Automatic. */
function chosenMeter(p) {
  return p.metric == null ? null : p.usage?.meters.find((m) => m.id === p.metric) ?? null;
}

/** The account's main metric (ring, folded card). */
function primaryMeter(p) {
  return chosenMeter(p) ?? automaticMeter(p.usage);
}

/** The meter nearest its limit; null when none has a percent. */
function fullest(meters) {
  const withPercent = meters.filter((m) => m.usedPercent != null);
  return withPercent.length ? withPercent.reduce((a, b) => (b.usedPercent > a.usedPercent ? b : a)) : null;
}

/** For the popover's one-line rows: the chosen meter; on Automatic the one nearest its limit. */
function rowMeter(p) {
  return chosenMeter(p) ?? fullest(p.usage.meters) ?? automaticMeter(p.usage);
}

/** With a chosen meter: the fullest of the others, once it reaches the first alert level (80 %). */
function nearLimit(p) {
  const chosen = chosenMeter(p);
  const other = chosen && fullest(p.usage.meters.filter((m) => m.id !== chosen.id));
  return other && other.usedPercent >= 80 ? other : null;
}

/** "Claude", or "Claude Work" with the account's name in grey. */
function accountTitle(p) {
  return [p.name, p.accountName ? h("span", { class: "account" }, ` ${p.accountName}`) : null];
}

/** Whether a meter's headline is money or a count rather than a percent. */
function showsAmount(meter, provider) {
  return meter.used != null && meter.unit !== "percent" && (PAY_AS_YOU_GO.has(provider) || meter.usedPercent == null);
}

/** "34%" for a plan limit, "$42.18" for spend. */
function meterValue(meter, provider) {
  if (showsAmount(meter, provider)) return amount(meter.used, meter.unit);
  return meter.usedPercent != null ? percent(meter.usedPercent) : "–";
}

/** "14:05" in the user's own clock format. */
function clock(unix) {
  return new Date(unix * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
}

// MARK: - Shared views

function meterRow(meter, provider) {
  const value = meterValue(meter, provider);
  const bar = meter.usedPercent != null
    ? h("div", { class: "bar" }, h("div", { class: "bar-fill" }))
    : null;
  if (bar) bar.firstChild.style.width = `${Math.min(Math.max(meter.usedPercent, 0), 100)}%`;
  const text = detail(meter);
  const plain = meter.usedPercent == null && showsAmount(meter, provider);
  return h("div", { class: `meter ${plain ? "plain" : level(meter.usedPercent)}` },
    h("div", { class: "meter-top" },
      h("span", { class: "meter-label" }, meter.label),
      h("span", { class: "meter-value" }, value)),
    bar,
    text ? h("span", { class: "muted" }, text) : null);
}
