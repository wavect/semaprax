// ---- offline queue view ----
// Pure projection of the controller's model. It owns only unsent input and
// reports every decision through act(verb, data); it never stores or fetches.
function queueView(root, h, labels, fields, enums, act) {
  const draft = { device: "", key: "", values: Object.create(null) };
  let busy = false;
  let wasBusy = false;
  let phase = null;
  let sentAt = -1; // pending length when a capture was submitted

  const members = (f) => enums[f.enum] || [];
  const send = (verb, data) => {
    if (busy) return;
    act(verb, data);
  };
  const button = (text, verb, data) =>
    h("button", { type: "button", disabled: busy, onclick: () => send(verb, data && data()) }, text);
  const field = (id, text, control) => h("p", {}, h("label", { for: id }, text), " ", control);
  const input = (id, key, store, extra) =>
    h("input", {
      id,
      type: "text",
      autocomplete: "off",
      autocapitalize: "none",
      spellcheck: "false",
      value: store[key] ?? "",
      oninput: (e) => (store[key] = e.target.value),
      ...extra,
    });
  const select = (id, f, options) => {
    const known = options.some((o) => o.value === draft.values[f.name]);
    if (!known) draft.values[f.name] = options.length ? options[0].value : "";
    return h(
      "select",
      { id, onchange: (e) => (draft.values[f.name] = e.target.value) },
      options.map((o) => h("option", { value: o.value, selected: o.value === draft.values[f.name] }, o.text)),
    );
  };
  const shown = (model, f, row) => {
    const v = row[f.name];
    if (f.type === "ref") {
      const hit = model.choices.find((c) => c.id === Number(v));
      return hit ? hit.title : String(v);
    }
    if (f.type === "enum" && typeof v === "number") return members(f)[v] ?? String(v);
    return String(v ?? "");
  };
  const summary = (model, row) =>
    fields.map((f) => (f.type === "ref" ? shown(model, f, row) : `${f.label}: ${shown(model, f, row)}`)).join(" · ");
  const details = (model, row) =>
    h("dl", {}, fields.map((f) => [h("dt", {}, f.label), h("dd", {}, shown(model, f, row))]));
  const submit = (verb, data) => (e) => {
    e.preventDefault();
    send(verb, data());
  };

  function locked() {
    return h(
      "form",
      { novalidate: true, onsubmit: submit("unlock", () => ({ device: draft.device, key: draft.key })) },
      field("oq-device", labels.device, input("oq-device", "device", draft, { inputmode: "numeric" })),
      field("oq-key", labels.key, input("oq-key", "key", draft, { type: "password", maxlength: "64", autocomplete: "off" })),
      h(
        "div",
        { class: "bar" },
        h("button", { type: "submit", disabled: busy }, labels.unlock),
        button(labels.prepare, "prepare", () => ({ device: draft.device })),
      ),
    );
  }

  function confirm(model) {
    return h(
      "form",
      { onsubmit: submit("confirm", () => undefined) },
      h("p", { id: "oq-warning", class: "warn" }, labels.warning),
      field(
        "oq-recovery",
        labels.recovery,
        h("input", {
          id: "oq-recovery",
          type: "text",
          readonly: true,
          size: "64",
          autocomplete: "off",
          spellcheck: "false",
          "aria-describedby": "oq-warning",
          value: model.key,
          onfocus: (e) => e.target.select(),
        }),
      ),
      h("div", { class: "bar" }, h("button", { type: "submit", disabled: busy }, labels.confirm), button(labels.lock, "lock")),
    );
  }

  function capture(model) {
    const controls = fields.map((f) => {
      const id = `oq-f-${f.name}`;
      if (f.type === "ref")
        return field(id, f.label, select(id, f, model.choices.map((c) => ({ value: String(c.id), text: c.title }))));
      if (f.type === "enum")
        return field(id, f.label, select(id, f, members(f).map((m) => ({ value: String(m), text: String(m) }))));
      return field(id, f.label, input(id, f.name, draft.values, { inputmode: "numeric" }));
    });
    const data = () => {
      sentAt = model.pending.length;
      return Object.fromEntries(fields.map((f) => [f.name, String(draft.values[f.name] ?? "")]));
    };
    return h(
      "form",
      { novalidate: true, onsubmit: submit("capture", data) },
      controls,
      h("div", { class: "bar" }, h("button", { type: "submit", disabled: busy }, labels.capture)),
    );
  }

  function active(model) {
    const note = (flag, text) => flag && model.message !== text && h("p", { class: "warn" }, text);
    return [
      h(
        "div",
        { class: "bar" },
        button(labels.refresh, "refresh"),
        button(labels.sync, "sync"),
        button(labels.lock, "lock"),
      ),
      note(model.held, labels.held),
      note(model.full, labels.full),
      model.conflict &&
        model.pending.length > 0 &&
        h(
          "div",
          { class: "changes" },
          note(true, labels.conflict),
          h("h3", {}, labels.local),
          details(model, model.pending[0]),
          h("h3", {}, labels.remote),
          details(model, model.conflict),
          h("div", { class: "bar" }, button(labels.keep, "keep")),
        ),
      !model.held && !model.full && capture(model),
      h("h3", { id: "oq-pending" }, labels.pending),
      model.pending.length
        ? h("ul", { "aria-labelledby": "oq-pending" }, model.pending.map((row) => h("li", {}, summary(model, row))))
        : h("p", { class: "mut" }, labels.empty),
    ];
  }

  return function render(model) {
    busy = !!model.busy;
    if (model.phase !== phase || model.phase === "locked" && model.reset) {
      // Leaving or entering the locked screen never keeps the typed key.
      draft.key = "";
      draft.values = Object.create(null);
      if (model.phase === "locked") draft.device = "";
      phase = model.phase;
    }
    if (busy) draft.key = "";
    if (!busy && sentAt >= 0) {
      if (model.pending.length > sentAt)
        for (const f of fields) if (f.type !== "ref") delete draft.values[f.name];
      sentAt = -1;
    }
    const status = h("p", { role: "status", tabindex: "-1", class: "banner", hidden: !model.message }, model.message);
    const body =
      model.phase === "active" ? active(model) : model.phase === "confirm" ? confirm(model) : locked();
    root.replaceChildren(
      h(
        "section",
        { "aria-labelledby": "oq-title", "aria-busy": busy ? "true" : "false" },
        h("h2", { id: "oq-title" }, labels.title),
        status,
        body,
      ),
    );
    if (wasBusy && !busy && model.message) status.focus();
    wasBusy = busy;
  };
}
