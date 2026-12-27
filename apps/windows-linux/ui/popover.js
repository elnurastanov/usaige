// The tray popover (like the macOS menu bar popover, SPEC §3.2): the favorite with all its meters, then one line
// per other connected account showing its main metric (on Automatic the meter closest to its limit); a click on a line
// opens its card.
// Helpers and shared views: common.js. Escape or a click elsewhere closes it.
"use strict";

let state = null;
let lastHeight = 0;
/** The tallest the panel may be (from the app: 520 px, or 70 % of a small screen). */
let maxHeight = 520;

function section(p) {
  const usage = p.usage;
  const alert = p.lastAlert;
  const head = h("div", { class: "section-head" },
    h("span", { class: "logo-small" }, icons.logo(p.provider)),
    h("strong", { class: "name" }, accountTitle(p)),
    usage?.plan ? h("span", { class: "plan-grey" }, usage.plan) : null,
    h("span", { class: "star", title: "Your favorite" }, icons.star()),
    h("span", { class: "spacer" }),
    alert ? h("span", { class: `alert-sent ${alert.level >= 95 ? "high" : ""}` }, `${alert.level}% alert sent`) : null,
    p.busy && !usage ? h("span", { class: "spinner", "aria-label": "Loading" }) : null);
  const body = [];
  if (usage) {
    // The chosen meter first.
    const chosen = chosenMeter(p);
    const meters = chosen ? [chosen, ...usage.meters.filter((m) => m !== chosen)] : usage.meters;
    body.push(...meters.map((m) => meterRow(m, p.provider)));
    if (!usage.meters.length) body.push(h("span", { class: "muted" }, "No limits reported for this plan."));
  }
  if (p.error) body.push(h("div", { class: "error", role: "status" }, icons.warning(), h("span", {}, p.error)));
  return h("section", { class: `section ${p.provider}`, "aria-label": p.title }, head, body);
}

function row(p) {
  const usage = p.usage;
  const meter = usage ? rowMeter(p) : null;
  const usual = meter == null || meter.id === primaryMeter(p)?.id;
  const near = usage ? nearLimit(p) : null;
  const plain = meter != null && meter.usedPercent == null && showsAmount(meter, p.provider);
  const bar = h("div", { class: `bar ${meter?.usedPercent == null ? "empty" : ""}` }, h("div", { class: "bar-fill" }));
  if (meter?.usedPercent != null) bar.firstChild.style.width = `${Math.min(Math.max(meter.usedPercent, 0), 100)}%`;
  const needsAttention = p.error != null && meter == null;
  return h("button", {
    type: "button",
    class: `row ${p.provider} ${plain ? "plain" : level(meter?.usedPercent)}`,
    title: p.error ?? `Open ${p.title} in Usaige`,
    onclick: () => invoke("open_window", { account: p.id }),
  },
  h("span", { class: "logo-small" }, icons.logo(p.provider)),
  h("span", { class: "row-name" }, h("span", {}, accountTitle(p)),
    near ? h("small", { class: `near ${level(near.usedPercent)}` }, `${near.label} ${meterValue(near, p.provider)}`)
      : usual ? null : h("small", {}, meter.label)),
  needsAttention
    ? h("span", { class: "row-attention" }, "Needs attention")
    : [bar, h("span", { class: "row-value" }, meter ? meterValue(meter, p.provider) : "–")],
  p.error && !needsAttention ? h("span", { class: "row-attention-icon", "aria-label": p.error }, icons.warning()) : null);
}

function empty() {
  return h("div", { class: "empty" },
    h("strong", {}, "No providers connected"),
    h("span", { class: "muted" },
      "Right-click the tray icon, choose Open Usaige, then click Connect next to a provider."),
    h("button", { type: "button", class: "link-button", onclick: () => invoke("open_window") }, "Open Usaige"));
}

function renderUpdate() {
  const { update } = state;
  document.getElementById("update").hidden = !update;
  if (!update) return;
  const copy = updateCopy(update);
  const downloading = update.stage.kind === "downloading";
  const percent = downloading ? updatePercent(update.stage) : null;
  document.getElementById("update").classList.toggle("failed", !!copy.error);
  document.getElementById("update-text").textContent = copy.line;
  const button = document.getElementById("update-button");
  button.hidden = !copy.command;
  button.textContent = copy.short ?? copy.button;
  button.title = copy.button;
  const value = document.getElementById("update-value");
  value.hidden = !downloading;
  value.textContent = percent == null ? "" : `${percent}%`;
  const bar = document.getElementById("update-bar");
  bar.hidden = !downloading;
  bar.firstElementChild.style.width = `${percent ?? 0}%`;
}

function render() {
  if (!state) return;
  const connected = state.providers.filter((p) => p.connected);
  const favorite = connected.find((p) => p.favorite) ?? connected[0];
  const others = connected.filter((p) => p !== favorite);
  document.getElementById("sections").replaceChildren(...(connected.length
    ? [section(favorite), others.length ? h("div", { class: "rows" }, others.map(row)) : null].filter(Boolean)
    : [empty()]));

  const refresh = document.getElementById("refresh");
  refresh.disabled = state.refreshing || !connected.length;
  refresh.classList.toggle("busy", state.refreshing);

  renderUpdate();

  const footer = document.getElementById("footer");
  footer.hidden = !connected.length || state.lastRefresh == null;
  if (!footer.hidden) footer.textContent = `Usage updated ${clock(state.lastRefresh)}`;
  fitHeight();
}

/** Asks the app to make the popover exactly as tall as its panel. */
function fitHeight() {
  requestAnimationFrame(() => {
    // Header and footer stay; the list scrolls past the maximum.
    const panel = document.getElementById("panel");
    const scroll = document.getElementById("scroll");
    const chrome = panel.getBoundingClientRect().height - scroll.getBoundingClientRect().height;
    scroll.style.maxHeight = `${Math.max(120, maxHeight - chrome)}px`;
    const height = Math.ceil(panel.getBoundingClientRect().height);
    if (height && height !== lastHeight) {
      lastHeight = height;
      invoke("resize_popover", { height });
    }
  });
}

document.getElementById("refresh").addEventListener("click", () => invoke("refresh_all"));
document.getElementById("update-button").addEventListener("click", runUpdate);
document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") invoke("hide_popover");
});
/** Frame and desktop theme from the app (see popover.css). Asked again on focus, so theme changes show up. */
async function applyStyle() {
  const style = await invoke("popover_style");
  const root = document.documentElement;
  root.style.setProperty("--inset", `${style.inset}px`);
  root.style.setProperty("--panel-radius", `${style.radius}px`);
  maxHeight = style.maxHeight ?? maxHeight;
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
listenToDownload(renderUpdate);
invoke("get_state").then((s) => {
  state = s;
  render();
});
setInterval(render, 30_000);
