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
  codex: {
    connect: "Read ChatGPT plan limits from your Codex CLI. If Codex isn't signed in, its own sign-in opens in your browser.",
    disconnect: "Stop showing Codex usage. Codex stays signed in.",
  },
  gemini: {
    connect: "Read Google AI plan quotas from your Antigravity CLI (agy), signed in with Google.",
    disconnect: "Stop showing Gemini usage. Antigravity CLI stays signed in.",
  },
  copilot: { connect: "Paste a GitHub fine-grained token with the \"Plan\" (read) permission." },
  openrouter: { connect: "Paste an OpenRouter API key." },
  claude_api: { connect: "Paste an Anthropic Admin key." },
  openai_api: { connect: "Paste an OpenAI Admin key." },
  elevenlabs: { connect: "Paste an ElevenLabs API key." },
  deepseek: { connect: "Paste a DeepSeek API key." },
  xai: { connect: "Paste an xAI management key." },
  higgsfield: { connect: "Paste a Higgsfield API key." },
};

const BUDGET_HINT = "Needed for the ring and for 80% / 95% alerts. Without it you see dollars spent only.";

/** The key dialog's text per provider, and the one host the key is sent to. */
const KEYS = {
  claude_api: {
    title: "Connect Claude API",
    intro: "Paste an Admin key from Claude Console to see your API spend. Only an organization admin can create one.",
    field: "Admin key", placeholder: "sk-ant-admin01-…", host: "api.anthropic.com",
    budgetTitle: "Monthly budget", budgetHint: BUDGET_HINT, budgetDefault: "",
  },
  openai_api: {
    title: "Connect OpenAI API",
    intro: "Paste an Admin key from your OpenAI organization settings to see your API spend. Only an organization owner can create one.",
    field: "Admin key", placeholder: "sk-admin-…", host: "api.openai.com",
    budgetTitle: "Monthly budget", budgetHint: BUDGET_HINT, budgetDefault: "",
  },
  openrouter: {
    title: "Connect OpenRouter",
    intro: "Paste an OpenRouter API key. Its own credit limit, set on OpenRouter, becomes the meter. A free key works too.",
    field: "API key", placeholder: "sk-or-v1-…", host: "openrouter.ai",
  },
  deepseek: {
    title: "Connect DeepSeek",
    intro: "Paste a DeepSeek API key to see your prepaid balance. Usaige only reads the balance with it.",
    field: "API key", placeholder: "sk-…", host: "api.deepseek.com",
  },
  xai: {
    title: "Connect xAI",
    intro: "Paste a management key from the xAI console (Settings → Management keys), scoped to your team with billing read access. A normal API key can't read billing.",
    field: "Management key", placeholder: "xai-token-…", host: "management-api.x.ai",
  },
  elevenlabs: {
    title: "Connect ElevenLabs",
    intro: "Paste an ElevenLabs API key to see your plan's credits. A restricted key needs the \"User → Read\" permission.",
    field: "API key", placeholder: "sk_…", host: "api.elevenlabs.io",
  },
  higgsfield: {
    title: "Connect Higgsfield",
    intro: "Paste a Higgsfield API key from cloud.higgsfield.ai as KEY_ID:KEY_SECRET to see this month's estimated API spend. App plan credits have no API and can't be shown.",
    field: "API key", placeholder: "KEY_ID:KEY_SECRET", host: "api.higgsfield.ai",
    budgetTitle: "Monthly budget", budgetHint: BUDGET_HINT, budgetDefault: "",
  },
  copilot: {
    title: "Connect Copilot",
    intro: "Paste a GitHub fine-grained personal access token with the account permission \"Plan\" (read-only). Usaige reads this month's AI credits with it.",
    field: "Fine-grained token", placeholder: "github_pat_…", host: "api.github.com",
    budgetTitle: "Monthly AI credits included", budgetRequired: true,
    budgetHint: "Pro $15 · Pro+ $70 · Max $200 (1 AI credit = 1¢). GitHub's API doesn't report it.", budgetDefault: "15",
  },
};

/** Providers read through their own CLI, which signs in to an added account in a folder of its own. */
const CLIS = { anthropic: "Claude Code", codex: "Codex" };
/** What the user is signed in to in the browser. */
const SITES = { codex: "ChatGPT" };
const ADD_INTRO = {
  cursor: "Usaige gets its own key for this account too, shown in that account's Cursor dashboard.",
  claude_api: "Paste an Admin key from the other organization. Each account has its own budget and alerts.",
  openai_api: "Paste an Admin key from the other organization. Each account has its own budget and alerts.",
  copilot: "Paste a fine-grained token from the other GitHub account. Each account has its own allowance and alerts.",
};

let state = null;

// MARK: - Views

function ring(meter, provider) {
  const r = 31;
  const circumference = 2 * Math.PI * r;
  const value = meter.usedPercent;
  const text = showsAmount(meter, provider) && (meter.unit === "cents" || meter.unit === "balance")
    ? shortDollars(meter.used)
    : value == null ? "–" : percent(value);
  const fill = svg("0 0 72 72",
    ["circle", { class: "ring-track", cx: 36, cy: 36, r, "stroke-width": 7 }],
    ["circle", {
      class: "ring-fill", cx: 36, cy: 36, r, "stroke-width": 7,
      "stroke-dasharray": `${circumference}`,
      "stroke-dashoffset": `${circumference * (1 - Math.min(Math.max(value ?? 0, 0), 100) / 100)}`,
      opacity: value == null ? 0 : 1,
    }]);
  const plain = value == null && showsAmount(meter, provider);
  return h("div", { class: `ring ${plain ? "plain" : level(value)} ${text.length > 5 ? "small" : ""}`, role: "img", "aria-label": `${meter.label}: ${text}` },
    fill,
    h("span", { class: "ring-value", "aria-hidden": "true" }, text));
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
        type: "button", class: "danger",
        title: HELP[p.provider].disconnect ?? `Forget the key on this computer. It stays valid until you delete it at ${p.name}.`,
        onclick: () => (p.added ? removeDialog(p) : invoke("disconnect", { id: p.id })),
      }, "Disconnect"));
  }
  return h("div", { class: "actions" },
    // An added account the provider signed out: sign in again, or take the card away.
    p.added ? h("button", { type: "button", onclick: () => removeDialog(p) }, "Remove") : null,
    h("button", {
      type: "button", title: HELP[p.provider].connect,
      onclick: () => (p.usesKey ? keyDialog(p) : invoke("connect", { id: p.id })),
    }, "Connect"));
}

/** This account's own alerts switch; greyed out while usage alerts are off for all providers. */
function alertSwitch(p) {
  const input = h("input", {
    type: "checkbox", role: "switch", checked: p.alerts, disabled: !state.alertsEnabled,
    "aria-label": `Alerts for ${p.title}`,
    onchange: (e) => invoke("set_provider_alerts", { id: p.id, on: e.target.checked }),
  });
  return h("label", {
    class: `mini-switch ${state.alertsEnabled ? "" : "off"}`,
    title: state.alertsEnabled
      ? `80% and 95% alerts for ${p.title}.`
      : "Usage alerts are off for all providers. Turn them on above.",
  }, icons.bell(), h("span", {}, "Alerts"), input);
}

function alertNote(p) {
  const last = p.lastAlert;
  if (!last) return null;
  const text = last.level >= 95
    ? `95% alert sent at ${clock(last.at)}.`
    : `80% alert sent at ${clock(last.at)}. Next alert at 95%.`;
  return h("div", { class: `alert-note ${last.level >= 95 ? "high" : ""}`, role: "status" }, icons.bell(), h("span", {}, text));
}

function addAccountButton(p) {
  if (!p.offersAnother) return null;
  return h("button", {
    type: "button", class: "small", title: `Add another ${p.name} account.`, onclick: () => addDialog(p),
  }, "Add account");
}

/** The card's last line: the budget where there is one, and "Add account" on the provider's last card. */
function lastLine(p) {
  const add = addAccountButton(p);
  if (!p.hasBudget || !p.connected) return add ? h("div", { class: "budget-line end" }, add) : null;
  const budget = automaticMeter(p.usage);
  const lag = p.provider === "copilot" ? "" : " Data runs a few minutes behind.";
  let text;
  if (budget?.limit == null) {
    text = p.provider === "copilot"
      ? "Set your plan's monthly AI credits to see the share used and get alerts."
      : `No budget: dollars spent only, no alerts.${lag}`;
  } else {
    text = p.provider === "copilot" ? "Allowance is yours, set in Usaige. 1 AI credit = 1¢." : `Budget is yours, set in Usaige.${lag}`;
  }
  return h("div", { class: "budget-line" },
    h("span", { class: "muted" }, text),
    h("button", { type: "button", class: "small", onclick: () => budgetDialog(p) }, "Edit budget"),
    add);
}

/** The provider and, in grey, the account's name; a click renames it. */
function cardTitle(p) {
  if (!p.canName || !(p.connected || p.added)) return h("span", { class: "name" }, accountTitle(p));
  return h("button", {
    type: "button", class: "name rename",
    title: p.accountName ? "Rename this account" : "Name this account",
    onclick: () => renameDialog(p),
  }, accountTitle(p));
}

/** A limit under the ring: a click makes it the main metric. */
function choosable(meter, p) {
  return h("button", {
    type: "button", class: "choose",
    title: `Make ${meter.label} the main metric.`,
    onclick: () => invoke("set_metric", { id: p.id, meter: meter.id }),
  }, meterRow(meter, p.provider));
}

function card(p) {
  const usage = p.connected ? p.usage : null;
  const primary = usage ? primaryMeter(p) : null;
  const hasMeters = primary != null;
  const collapsed = p.collapsed && hasMeters;
  const near = hasMeters ? nearLimit(p) : null;
  // Folded with a second limit named: the head drops the plan and the word "Alerts" to keep the name readable. A
  // named pay-as-you-go account needs the room more than its kind of key ("Admin key").
  const tight = collapsed && near != null;
  const showsPlan = !tight && !(p.accountName && p.payAsYouGo);

  const head = h("div", { class: `card-head ${tight ? "tight" : ""}` },
    h("div", { class: "logo" }, icons.logo(p.provider)),
    cardTitle(p),
    usage?.plan && showsPlan ? h("span", { class: "plan" }, usage.plan) : null,
    p.connected ? h("button", {
      type: "button",
      class: `icon-button star ${p.favorite ? "on" : ""}`,
      title: p.favorite ? "Favorite: shown in the tray." : "Make favorite: show it in the tray.",
      "aria-label": p.favorite ? `${p.title} is your favorite` : `Make ${p.title} your favorite`,
      "aria-pressed": p.favorite ? "true" : "false",
      onclick: () => invoke("set_favorite", { id: p.id }),
    }, icons.star()) : null,
    h("span", { class: "spacer" }),
    collapsed && near
      ? h("span", { class: `near ${level(near.usedPercent)}` }, `${near.label.split(" (")[0]} ${meterValue(near, p.provider)}`)
      : null,
    collapsed
      ? h("span", { class: `collapsed-percent ${level(primary.usedPercent)}`, title: `${primary.label} — expand for details.` },
        meterValue(primary, p.provider))
      : null,
    p.connected ? alertSwitch(p) : null,
    actions(p),
    hasMeters ? h("button", {
      type: "button",
      class: `icon-button chevron ${collapsed ? "collapsed" : ""}`,
      title: collapsed ? "Show usage details" : "Hide usage details",
      "aria-label": collapsed ? `Expand ${p.title}` : `Collapse ${p.title}`,
      "aria-expanded": collapsed ? "false" : "true",
      onclick: () => invoke("set_collapsed", { id: p.id, collapsed: !collapsed }),
    }, icons.chevron()) : null);

  // With older usage still shown, say how old it is.
  const stale = p.error && p.usage?.fetchedAt ? ` Showing usage from ${clock(p.usage.fetchedAt)}.` : "";
  const error = p.error ? h("div", { class: "error", role: "status" }, icons.warning(), h("span", {}, p.error + stale)) : null;

  let details = null;
  if (!collapsed && hasMeters) {
    const amountLine = primary.used != null && primary.unit !== "percent"
      ? h("span", { class: "muted" }, primary.limit != null
        ? `${amount(primary.used, primary.unit)} of ${amount(primary.limit, primary.unit)}`
        : `${amount(primary.used, primary.unit)} ${primary.unit === "cents" ? "spent" : primary.unit === "balance" ? "left" : "used"}`)
      : null;
    const others = usage.meters.filter((m) => m.id !== primary.id);
    details = [
      h("div", { class: "details" },
        h("div", { class: "primary" },
          ring(primary, p.provider),
          h("div", { class: "primary-text" },
            h("span", { class: "primary-label" }, primary.label),
            amountLine,
            primary.resetsAt != null ? h("span", { class: "muted" }, `resets in ${countdown(primary.resetsAt)}`) : null,
            chosenMeter(p) ? h("button", {
              type: "button", class: "main-tag",
              title: "Your main metric. Click to go back to automatic.",
              "aria-label": "Main metric. Click to go back to automatic",
              onclick: () => invoke("set_metric", { id: p.id, meter: null }),
            }, "Main ×") : null)),
        others.length ? h("div", { class: "meters" }, others.map((m) => choosable(m, p))) : null),
      alertNote(p),
      lastLine(p),
    ];
  } else if (!hasMeters) {
    details = lastLine(p);
  }

  return h("article", { class: `card ${p.provider}`, id: `card-${p.id}`, "aria-label": p.title }, head, error, details);
}

// MARK: - Dialogs (a pasted key, a budget, accounts)

function dollarsToCents(text) {
  const value = parseFloat(String(text).replace(",", ".").replace(/[$\s]/g, ""));
  return Number.isFinite(value) && value > 0 ? Math.round(value * 100) : null;
}

function centsToDollars(cents) {
  return cents == null ? "" : String(Math.round(cents) / 100);
}

/** A modal dialog; `build(close)` returns its content. Escape and Cancel close it. */
function openDialog(label, build) {
  const dialog = h("dialog", { class: "dialog", "aria-label": label });
  const close = () => {
    dialog.close();
    dialog.remove();
  };
  dialog.addEventListener("cancel", (e) => {
    e.preventDefault();
    close();
  });
  dialog.append(build(close));
  document.body.append(dialog);
  dialog.showModal();
  return dialog;
}

function dialogTitle(p, text) {
  return h("div", { class: "dialog-title" }, h("div", { class: `logo ${p.provider}` }, icons.logo(p.provider)), h("h2", {}, text));
}

function keptIn(copy) {
  const store = state.platform === "windows" ? "Windows Credential Manager" : "your keyring";
  return `Kept in ${store} on this computer and sent only to ${copy.host}.`;
}

function keyDialog(p) {
  const copy = KEYS[p.provider];
  openDialog(copy.title, (close) => {
    const key = h("input", { type: "password", id: "key", placeholder: copy.placeholder, autocomplete: "off", spellcheck: "false", required: true });
    const budget = copy.budgetTitle
      ? h("input", { type: "text", id: "budget", inputmode: "decimal", placeholder: "100", value: centsToDollars(p.budget) || copy.budgetDefault })
      : null;
    const error = h("div", { class: "error", role: "alert", hidden: true });
    const submit = h("button", { type: "submit", class: "primary-button" }, "Connect");
    const form = h("form", {
      class: "dialog-body",
      onsubmit: async (e) => {
        e.preventDefault();
        if (!key.value.trim()) return key.focus();
        submit.disabled = true;
        submit.textContent = "Checking…";
        error.hidden = true;
        try {
          await invoke("connect_key", { id: p.id, key: key.value, budgetCents: budget ? dollarsToCents(budget.value) : null });
          close();
        } catch (message) {
          error.replaceChildren(icons.warning(), h("span", {}, String(message)));
          error.hidden = false;
          submit.disabled = false;
          submit.textContent = "Connect";
        }
      },
    },
    dialogTitle(p, copy.title),
    h("p", { class: "muted" }, copy.intro),
    h("label", { class: "field", for: "key" }, copy.field),
    key,
    h("span", { class: "muted" }, keptIn(copy)),
    budget ? [
      h("label", { class: "field", for: "budget" }, copy.budgetTitle, copy.budgetRequired ? null : h("span", { class: "muted" }, " (optional)")),
      h("div", { class: "money" }, h("span", { class: "muted" }, "$"), budget),
      h("span", { class: "muted" }, copy.budgetHint),
    ] : null,
    error,
    h("div", { class: "dialog-buttons" },
      h("button", { type: "button", onclick: close }, "Cancel"),
      submit));
    setTimeout(() => key.focus(), 0);
    return form;
  });
}

function budgetDialog(p) {
  const copy = KEYS[p.provider];
  openDialog(copy.budgetTitle, (close) => {
    const budget = h("input", { type: "text", id: "budget", inputmode: "decimal", placeholder: "none", value: centsToDollars(p.budget) });
    const form = h("form", {
      class: "dialog-body",
      onsubmit: (e) => {
        e.preventDefault();
        invoke("set_budget", { id: p.id, cents: dollarsToCents(budget.value) });
        close();
      },
    },
    h("h2", {}, copy.budgetTitle),
    h("div", { class: "money" }, h("span", { class: "muted" }, "$"), budget),
    h("span", { class: "muted" }, copy.budgetHint),
    h("div", { class: "dialog-buttons" },
      h("button", { type: "button", onclick: close }, "Cancel"),
      h("button", { type: "submit", class: "primary-button" }, "Save")));
    setTimeout(() => budget.select(), 0);
    return form;
  });
}

/** A name field with the reason the name can't be used under it. `changed(ready)` runs after every check. */
function nameField(label, value, p, except, changed) {
  const input = h("input", { type: "text", id: "account-name", placeholder: "Work", value, maxlength: 40, autocomplete: "off", spellcheck: "false" });
  const problem = h("span", { class: "problem", role: "alert", hidden: true });
  let latest = 0;
  const check = async () => {
    const turn = ++latest;
    const text = await invoke("name_problem", { provider: p.provider, name: input.value, except });
    if (turn !== latest) return; // typed on meanwhile
    problem.textContent = text ?? "";
    problem.hidden = !text;
    input.classList.toggle("invalid", !!text);
    changed(!text);
  };
  input.addEventListener("input", check);
  setTimeout(() => input.select(), 0);
  return { input, check, view: [h("label", { class: "field", for: "account-name" }, label), input, problem] };
}

/** "a Claude", "an OpenAI API". */
function withArticle(name) {
  return `${/^[AEIOUx]/.test(name) ? "an" : "a"} ${name}`;
}

/** Adds another account: its name, then the sign-in in the browser or a key. */
function addDialog(p) {
  const copy = p.usesKey ? KEYS[p.provider] : null;
  const cli = CLIS[p.provider];
  const title = `Add ${withArticle(p.name)} account`;
  const action = copy ? "Connect" : "Sign in";
  let working = false;
  let nameOk = true;
  const dialog = openDialog(title, (close) => {
    const cancel = () => {
      if (working) invoke("cancel_add");
      close();
    };
    const ready = () => nameOk && name.input.value.trim() && (!key || key.value.trim());
    const update = () => {
      submit.disabled = working || !ready();
    };
    const name = nameField("Name of the new account", "", p, null, (ok) => {
      nameOk = ok;
      update();
    });
    const key = copy
      ? h("input", { type: "password", id: "key", placeholder: copy.placeholder, autocomplete: "off", spellcheck: "false", oninput: update })
      : null;
    const budget = copy?.budgetTitle
      ? h("input", { type: "text", id: "budget", inputmode: "decimal", placeholder: "100", value: copy.budgetDefault })
      : null;
    const error = h("div", { class: "error", role: "alert", hidden: true });
    const waiting = h("span", { class: "waiting", hidden: true }, copy ? "Checking…" : "Finish in your browser…");
    const submit = h("button", { type: "submit", class: "primary-button", disabled: true }, action);
    const setWorking = (on) => {
      working = on;
      waiting.hidden = !on;
      name.input.disabled = on;
      update();
    };
    const form = h("form", {
      class: "dialog-body",
      onsubmit: async (e) => {
        e.preventDefault();
        if (working || !ready()) return;
        error.hidden = true;
        setWorking(true);
        try {
          await invoke("add_account", {
            provider: p.provider, name: name.input.value, key: key?.value ?? null,
            budgetCents: budget ? dollarsToCents(budget.value) : null,
          });
          close();
        } catch (problem) {
          setWorking(false);
          if (problem.kind === "same") {
            form.replaceChildren(...sameAccount(p, problem, close, () => {
              form.replaceChildren(...content);
              if (key) key.value = "";
              update();
            }));
          } else if (problem.kind !== "cancelled") {
            error.replaceChildren(icons.warning(), h("span", {}, problem.message ?? String(problem)));
            error.hidden = false;
          }
        }
      },
    },
    dialogTitle(p, title),
    h("p", {}, cli
      ? `${cli} signs in to it in a separate folder. The account in your terminal stays signed in.`
      : ADD_INTRO[p.provider] ?? "Paste a key from the other account. Each account has its own alerts."),
    name.view,
    copy
      ? [
        h("label", { class: "field", for: "key" }, copy.field),
        key,
        h("span", { class: "muted" }, keptIn(copy)),
        budget ? [
          h("label", { class: "field", for: "budget" }, copy.budgetTitle, copy.budgetRequired ? null : h("span", { class: "muted" }, " (optional)")),
          h("div", { class: "money" }, h("span", { class: "muted" }, "$"), budget),
        ] : null,
      ]
      : h("p", { class: "muted hint" },
        "Your browser opens next. If it is still signed in to your other account, switch accounts there first."),
    error,
    h("div", { class: "dialog-buttons" }, waiting,
      h("button", { type: "button", onclick: cancel }, "Cancel"),
      submit));
    const content = [...form.childNodes];
    return form;
  });
  // Escape closes the dialog: stop a sign-in that is still waiting too.
  dialog.addEventListener("cancel", () => {
    if (working) invoke("cancel_add");
  });
}

/** The add dialog's content after signing in to an account that is already here. */
function sameAccount(p, problem, close, again) {
  return [
    dialogTitle(p, "That is the same account"),
    h("p", {}, p.usesKey
      ? `This key belongs to an account that is already here as ${problem.existing}.`
      : `You signed in to ${problem.email ?? "that account"} again, which is already here as ${problem.existing}.`),
    h("p", {}, p.usesKey
      ? "Paste a key from the other account."
      : `Sign out of ${SITES[p.provider] ?? p.name} in your browser, or use a private window, then try again.`),
    h("div", { class: "dialog-buttons" },
      h("button", { type: "button", onclick: close }, "Cancel"),
      h("button", { type: "button", class: "primary-button", onclick: again }, "Try again")),
  ];
}

function renameDialog(p) {
  openDialog("Name this account", (close) => {
    let ok = true;
    const save = h("button", { type: "submit", class: "primary-button" }, "Save");
    const name = nameField("Name", p.accountName ?? "", p, p.id, (valid) => {
      ok = valid && (!p.added || name.input.value.trim() !== "");
      save.disabled = !ok;
    });
    return h("form", {
      class: "dialog-body",
      onsubmit: async (e) => {
        e.preventDefault();
        await name.check();
        if (!ok) return;
        await invoke("set_name", { id: p.id, name: name.input.value });
        close();
      },
    },
    dialogTitle(p, "Name this account"),
    name.view,
    p.added ? null : h("span", { class: "muted" }, `Leave it empty to show just ${p.name}.`),
    h("div", { class: "dialog-buttons" },
      h("button", { type: "button", onclick: close }, "Cancel"),
      save));
  });
}

/** Asks before an added account is taken out of Usaige. */
function removeDialog(p) {
  const cli = CLIS[p.provider];
  const title = `Disconnect ${p.title}?`;
  openDialog(title, (close) => h("form", {
    class: "dialog-body",
    onsubmit: (e) => {
      e.preventDefault();
      invoke("disconnect", { id: p.id });
      close();
    },
  },
  dialogTitle(p, title),
  cli
    ? [
      h("p", {}, `Usaige signs ${cli} out of ${p.accountName} and deletes the folder it made for it.`),
      h("p", {}, "Your other accounts, and the one in your terminal, stay signed in."),
    ]
    : h("p", {}, p.usesKey
      ? `Usaige forgets the key for ${p.accountName}. It stays valid until you delete it at ${p.name}.`
      : `Usaige forgets its Cursor key for ${p.accountName}. Delete it in the Cursor dashboard to revoke it now.`),
  h("div", { class: "dialog-buttons" },
    h("button", { type: "button", onclick: close }, "Cancel"),
    h("button", { type: "submit", class: "danger" }, "Disconnect"))));
}

// MARK: - Render

/** The header's update button and the "Check for updates" row. */
function renderUpdate() {
  const { update, updated, updateCheck } = state;
  const stage = update?.stage;
  const downloading = stage?.kind === "downloading";
  const copy = update && updateCopy(update);

  const button = document.getElementById("update");
  button.hidden = !update;
  button.textContent = copy?.button ?? "";
  button.disabled = !copy?.command;
  button.classList.toggle("progress", downloading);
  button.style.setProperty("--done", `${(downloading && updatePercent(stage)) || 0}%`);

  const checkNow = document.getElementById("check-now");
  const checking = updateCheck.checking;
  checkNow.disabled = checking || state.demo || stage?.kind === "installing";
  checkNow.classList.toggle("busy", checking);
  checkNow.textContent = downloading ? "Cancel" : checking ? "Checking" : "Check now";
  checkNow.title = downloading ? "Stop the download." : "Ask GitHub now whether a newer Usaige is out.";

  // A failed check hides neither an update that is on its way nor the button to get it.
  const plain = checking || (updateCheck.problem && (!stage || stage.kind === "available"));
  let text = updateStatus(state);
  let link = null;
  if (copy && !plain) {
    text = copy.status;
    link = copy.link;
  } else if (updated && !plain) {
    text = `Updated to ${updated.version}`;
    link = "What's new";
  }
  document.getElementById("updates-text").textContent = link ? `${text} · ` : text;
  const page = document.getElementById("update-page");
  page.hidden = !link;
  page.textContent = link ?? "";
  document.getElementById("updates-detail").classList.toggle("error-text",
    !checking && (plain ? !!updateCheck.problem : !!copy?.error));
}

function render() {
  if (!state) return;
  const list = document.getElementById("providers");
  const scroll = list.scrollTop;
  const plans = state.providers.filter((p) => !p.payAsYouGo);
  const spend = state.providers.filter((p) => p.payAsYouGo);
  list.replaceChildren(
    h("h2", { class: "section-title" }, "Subscriptions"),
    ...plans.map(card),
    h("h2", { class: "section-title" }, "Pay-as-you-go"),
    ...spend.map(card));
  list.scrollTop = scroll;

  if (state.focus) {
    document.getElementById(`card-${state.focus}`)?.scrollIntoView({ block: "start", behavior: "smooth" });
    invoke("take_focus");
    state.focus = null;
  }

  document.getElementById("tagline").textContent = state.demo
    ? "Demo: sample data, nothing is fetched."
    : "Your AI limits and spend in one place.";
  document.getElementById("show-in-tray").checked = state.showInTray;
  document.getElementById("check-updates").checked = state.checkUpdates;
  renderUpdate();
  const login = document.getElementById("open-at-login");
  login.checked = state.openAtLogin;
  login.disabled = state.demo;
  document.getElementById("alerts-enabled").checked = state.alertsEnabled;
  const sound = document.getElementById("alert-sound");
  sound.checked = state.alertSound;
  sound.disabled = !state.alertsEnabled;
  document.getElementById("updated").textContent = lastUpdated(state);

  const refresh = document.getElementById("refresh");
  refresh.disabled = state.refreshing || !state.providers.some((p) => p.connected);
  refresh.classList.toggle("busy", state.refreshing);
}

// MARK: - Start

document.getElementById("show-in-tray").addEventListener("change", (e) => {
  invoke("set_show_in_tray", { show: e.target.checked });
});
document.getElementById("open-at-login").addEventListener("change", async (e) => {
  const error = document.getElementById("login-error");
  try {
    await invoke("set_open_at_login", { on: e.target.checked });
    error.hidden = true;
  } catch (message) {
    error.textContent = String(message);
    error.hidden = false;
  }
});
document.getElementById("check-updates").addEventListener("change", (e) => {
  invoke("set_check_updates", { on: e.target.checked });
});
document.getElementById("check-now").addEventListener("click", () => {
  invoke(state?.update?.stage.kind === "downloading" ? "cancel_update" : "check_updates_now");
});
document.getElementById("update").addEventListener("click", runUpdate);
document.getElementById("update-page").addEventListener("click", () => invoke("open_update"));
document.getElementById("alerts-enabled").addEventListener("change", (e) => {
  invoke("set_alerts", { on: e.target.checked });
});
document.getElementById("alert-sound").addEventListener("change", (e) => {
  invoke("set_alert_sound", { on: e.target.checked });
});
document.getElementById("refresh").addEventListener("click", () => invoke("refresh_all"));

listen("state", (event) => {
  state = event.payload;
  render();
});
listenToDownload(renderUpdate);
invoke("get_state").then((s) => {
  state = s;
  render();
});
// Countdowns and "updated … ago" move on their own.
setInterval(render, 30_000);
