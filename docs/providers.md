# Connecting providers

Click **Connect** next to a provider in the Usaige window. Some providers use a tool you already have; the others
ask you to paste a key. A pasted key stays on your computer (Keychain on macOS, Credential Manager on Windows, your
keyring on Linux) and is sent only to that provider. **Disconnect** forgets Usaige's copy; the key itself keeps
working until you delete it at the provider.

Use a key made just for Usaige, with the least access the provider allows, so you can revoke it on its own.

## Subscriptions

### Claude (Pro, Max, Team)
Needs [Claude Code](https://claude.com/claude-code). If it is signed in, Connect is instant. Otherwise Claude
Code's own sign-in opens in your browser. Shows the 5-hour session and weekly limits, plus Opus/Sonnet weekly and
extra usage when your plan has them.

### Cursor
Connect opens Cursor's login in your browser. Usaige then gets its own API key, named "Usaige (your computer)",
which you can see and delete in your Cursor dashboard. Shows included usage, Auto and API model usage, on-demand
spend and the billing-cycle reset.

### Codex (ChatGPT plans)
Needs the Codex CLI, signed in with your ChatGPT account (`codex login`). Shows the 5-hour and weekly limits.

### GitHub Copilot
1. On GitHub: Settings → Developer settings → Personal access tokens → **Fine-grained tokens** → Generate.
2. Under **Account permissions**, set **Plan** to **Read-only**. Nothing else is needed.
3. Paste the token (`github_pat_…`) and your plan's monthly AI credits (Pro $15, Pro+ $70, Max $200). GitHub
   doesn't report the allowance, so Usaige asks for it.

### Gemini (Google AI plans)
Needs the Antigravity CLI 1.5.22 or newer, signed in with Google. Shows your plan's quotas. Gemini API billing is
not covered.

### ElevenLabs
1. On ElevenLabs: your profile → **API keys** → Create.
2. You can restrict the key: Usaige only needs **User → Read**.
3. Paste the key (`sk_…`). Shows the credits used this period against your plan and when they refill, plus
   overage when there is some.

## Pay-as-you-go

### OpenRouter
Paste any OpenRouter API key (`sk-or-v1-…`); a free key works too. The key's own credit limit, set on OpenRouter,
becomes the meter. Shows spend against that limit, free requests today and spend this month.

### Claude API
Paste an **Admin key** (`sk-ant-admin…`) from Claude Console → Settings → Admin keys. Only an organization admin
can create one; a normal API key can't read costs. Shows spend this month and today. Add a monthly budget to get a
ring and 80 % / 95 % alerts.

### OpenAI API
Paste an **Admin key** (`sk-admin-…`) from your OpenAI organization settings → Admin keys. Only an organization
owner can create one. Same meters and budget as Claude API.

### DeepSeek
Paste a DeepSeek API key (`sk-…`) from platform.deepseek.com → API keys. Shows your prepaid balance (and granted
credit) in US dollars. An account topped up in yuan shows a note instead, because Usaige shows US dollars only.

### xAI (Grok API)
A normal xAI API key can't read billing; Usaige needs a **management key**.
1. In the xAI console: Settings → **Management keys** → Create.
2. Scope it to your **team** and give it read access to billing.
3. Paste the key. Shows spend this billing month against your team's spending limit, and prepaid credits left.

### Higgsfield
Only the Higgsfield developer API has usage data. Credits of the Higgsfield app plans have no official API, so
Usaige can't show them.
1. On cloud.higgsfield.ai: create an API key. You get a key ID and a secret.
2. Paste them as one line, `KEY_ID:KEY_SECRET`.
3. Shows this month's estimated API spend (Higgsfield's own estimate, which can lag a little). Add a monthly
   budget to get a ring and alerts.

## When a card shows an error
- **"… didn't accept Usaige's key"**: the key was deleted or lacks a permission. Disconnect, then Connect with a
  new key.
- **"Can't reach …"**: you're offline or the provider is down. The last usage stays on the card with its time;
  Usaige tries again every 5 minutes.
- **"… has an unexpected shape"**: the provider probably changed its API. Please
  [open an issue](https://github.com/elnurastanov/usaige/issues) (no keys or account details in it).
