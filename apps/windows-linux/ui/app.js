// Usaige providers window. Renders the state the app sends (`state` event) and calls its commands.
// Helpers and shared views: common.js.
"use strict";

const HELP = {
  anthropic: {
    connect: "Read Claude limits from your Claude Code. If Claude Code isn't signed in, its own sign-in opens in your browser.",
    disconnect: "Stop showing Claude usage. Claude Code stays signed in.",
  },
  cursor: {
    connect: "Sign in to Cursor in your browser. Usaige gets its own API key, shown in your Cursor dashboard.",
    disconnect: "Forget Usaige's Cursor key on this computer. Delete it in the Cursor dashboard to revoke it now.",
  },
};

let state = null;

// MARK: - Views

function ring(meter) {
  const r = 31;
  const circumference = 2 * Math.PI * r;
  const value = meter.usedPercent;
  const fill = svg("0 0 72 72",
    ["circle", { class: "ring-track", cx: 36, cy: 36, r, "stroke-width": 7 }],
    ["circle", {
      class: "ring-fill", cx: 36, cy: 36, r, "stroke-width": 7,
      "stroke-dasharray": `${circumference}`,
      "stroke-dashoffset": `${circumference * (1 - Math.min(Math.max(value ?? 0, 0), 100) / 100)}`,
      opacity: value == null ? 0 : 1,
    }]);
  return h("div", { class: `ring ${level(value)}`, role: "img", "aria-label": `${meter.label}: ${value == null ? "no data" : percent(value)}` },
    fill,
    h("span", { class: "ring-value", "aria-hidden": "true" }, value == null ? "–" : percent(value)));
}

function actions(p) {
  if (p.signingIn) {
    return h("div", { class: "actions" },
      h("span", { class: "spinner", "aria-hidden": "true" }),
      h("span", { class: "waiting" }, "Finish in your browser…"),
      h("button", { type: "button", onclick: () => invoke("cancel_sign_in", { id: p.id }) }, "Cancel"));
  }
  if (p.connected) {
    return h("div", { class: "actions" },
      p.busy ? h("span", { class: "spinner", "aria-label": "Refreshing" }) : null,
      h("button", {
        type: "button", class: "danger", title: HELP[p.id].disconnect,
        onclick: () => invoke("disconnect", { id: p.id }),
      }, "Disconnect"));
  }
  return h("div", { class: "actions" },
    h("button", { type: "button", title: HELP[p.id].connect, onclick: () => invoke("connect", { id: p.id }) }, "Connect"));
}

function card(p) {
  const usage = p.connected ? p.usage : null;
  const primary = usage ? primaryMeter(usage) : null;
  const hasMeters = primary != null;
  const collapsed = p.collapsed && hasMeters;

  const head = h("div", { class: "card-head" },
    h("div", { class: "logo" }, icons.logo(p.id)),
    h("span", { class: "name" }, p.name),
    usage?.plan ? h("span", { class: "plan" }, usage.plan) : null,
    p.connected ? h("button", {
      type: "button",
      class: `icon-button star ${p.favorite ? "on" : ""}`,
      title: p.favorite ? "Favorite: shown in the tray." : "Make favorite: show it in the tray.",
      "aria-label": p.favorite ? `${p.name} is your favorite` : `Make ${p.name} your favorite`,
      "aria-pressed": p.favorite ? "true" : "false",
      onclick: () => invoke("set_favorite", { id: p.id }),
    }, icons.star()) : null,
    h("span", { class: "spacer" }),
    collapsed && primary.usedPercent != null
      ? h("span", { class: `collapsed-percent ${level(primary.usedPercent)}`, title: `${primary.label} — expand for details.` },
        percent(primary.usedPercent))
      : null,
    actions(p),
    hasMeters ? h("button", {
      type: "button",
      class: `icon-button chevron ${collapsed ? "collapsed" : ""}`,
      title: collapsed ? "Show usage details" : "Hide usage details",
      "aria-label": collapsed ? `Expand ${p.name}` : `Collapse ${p.name}`,
      "aria-expanded": collapsed ? "false" : "true",
      onclick: () => invoke("set_collapsed", { id: p.id, collapsed: !collapsed }),
    }, icons.chevron()) : null);

  const error = p.error ? h("div", { class: "error", role: "status" }, icons.warning(), h("span", {}, p.error)) : null;

  let details = null;
  if (!collapsed && hasMeters) {
    const amountLine = primary.used != null && primary.limit != null && primary.unit !== "percent"
      ? h("span", { class: "muted" }, `${amount(primary.used, primary.unit)} of ${amount(primary.limit, primary.unit)}`)
      : null;
    const others = usage.meters.filter((m) => m.id !== primary.id);
    details = h("div", { class: "details" },
      h("div", { class: "primary" },
        ring(primary),
        h("div", { class: "primary-text" },
          h("span", { class: "primary-label" }, primary.label),
          amountLine,
          primary.resetsAt != null ? h("span", { class: "muted" }, `resets in ${countdown(primary.resetsAt)}`) : null)),
      others.length ? h("div", { class: "meters" }, others.map(meterRow)) : null);
  }

  return h("article", { class: `card ${p.id}`, "aria-label": p.name }, head, error, details);
}

function render() {
  if (!state) return;
  const list = document.getElementById("providers");
  const scroll = list.scrollTop;
  list.replaceChildren(...state.providers.map(card));
  list.scrollTop = scroll;

  document.getElementById("show-in-tray").checked = state.showInTray;
  document.getElementById("updated").textContent = lastUpdated(state);

  const refresh = document.getElementById("refresh");
  refresh.disabled = state.refreshing || !state.providers.some((p) => p.connected);
  refresh.classList.toggle("busy", state.refreshing);
}

// MARK: - Start

document.getElementById("show-in-tray").addEventListener("change", (e) => {
  invoke("set_show_in_tray", { show: e.target.checked });
});
document.getElementById("refresh").addEventListener("click", () => invoke("refresh_all"));

listen("state", (event) => {
  state = event.payload;
  render();
});
invoke("get_state").then((s) => {
  state = s;
  render();
});
// Countdowns and "updated … ago" move on their own.
setInterval(render, 30_000);
