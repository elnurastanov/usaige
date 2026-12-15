// The tray popover: usage grouped by provider, favorite first (like the macOS menu bar popover).
// Helpers and shared views: common.js. Escape or a click elsewhere closes it.
"use strict";

let state = null;
let lastHeight = 0;

function section(p) {
  const usage = p.usage;
  const head = h("div", { class: "section-head" },
    h("span", { class: "logo-small" }, icons.logo(p.id)),
    h("strong", { class: "name" }, p.name),
    usage?.plan ? h("span", { class: "plan-grey" }, usage.plan) : null,
    h("span", { class: "spacer" }),
    p.busy && !usage ? h("span", { class: "spinner", "aria-label": "Loading" }) : null);
  const body = [];
  if (usage) {
    body.push(...usage.meters.map(meterRow));
    if (!usage.meters.length) body.push(h("span", { class: "muted" }, "No limits reported for this plan."));
  }
  if (p.error) body.push(h("div", { class: "error", role: "status" }, icons.warning(), h("span", {}, p.error)));
  return h("section", { class: `section ${p.id}`, "aria-label": p.name }, head, body);
}

function empty() {
  return h("div", { class: "empty" },
    h("strong", {}, "No providers connected"),
    h("span", { class: "muted" },
      "Right-click the tray icon, choose Open Usaige, then click Connect next to a provider."),
    h("button", { type: "button", class: "link-button", onclick: () => invoke("open_window") }, "Open Usaige"));
}

function render() {
  if (!state) return;
  const connected = state.providers.filter((p) => p.connected).sort((a, b) => b.favorite - a.favorite);
  document.getElementById("sections").replaceChildren(...(connected.length ? connected.map(section) : [empty()]));

  const refresh = document.getElementById("refresh");
  refresh.disabled = state.refreshing || !connected.length;
  refresh.classList.toggle("busy", state.refreshing);

  const footer = document.getElementById("footer");
  footer.hidden = !connected.length || state.lastRefresh == null;
  if (!footer.hidden) {
    const time = new Date(state.lastRefresh * 1000).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
    footer.textContent = `Usage updated ${time}`;
  }
  fitHeight();
}

/** Asks the app to make the popover exactly as tall as its panel. */
function fitHeight() {
  requestAnimationFrame(() => {
    const height = Math.ceil(document.getElementById("panel").getBoundingClientRect().height);
    if (height && height !== lastHeight) {
      lastHeight = height;
      invoke("resize_popover", { height });
    }
  });
}

document.getElementById("refresh").addEventListener("click", () => invoke("refresh_all"));
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") invoke("hide_popover");
});
/** Frame and desktop theme from the app (see popover.css). Asked again on focus, so theme changes show up. */
async function applyStyle() {
  const style = await invoke("popover_style");
  const root = document.documentElement;
  root.style.setProperty("--inset", `${style.inset}px`);
  root.style.setProperty("--panel-radius", `${style.radius}px`);
  root.classList.toggle("blur", style.blur);
  const theme = style.theme;
  root.classList.toggle("themed", !!theme);
  root.classList.toggle("scheme-dark", !!theme?.dark);
  root.classList.toggle("scheme-light", !!theme && !theme.dark);
  if (theme) {
    root.style.setProperty("--theme-bg", theme.background);
    root.style.setProperty("--theme-text", theme.text);
    root.style.setProperty("--theme-font", theme.font ? JSON.stringify(theme.font) : "system-ui");
  }
  fitHeight();
}

window.addEventListener("focus", () => {
  applyStyle();
  render();
});
applyStyle();

listen("state", (event) => {
  state = event.payload;
  render();
});
invoke("get_state").then((s) => {
  state = s;
  render();
});
setInterval(render, 30_000);
