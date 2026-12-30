const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);

/** Lo que no cambia mientras la ventana está abierta. */
let info;
/** Cómo está todo ahora. Lo devuelve cada orden. */
let view;

// ---------------------------------------------------------------- Órdenes

let queue = Promise.resolve();

/** Manda las órdenes de una en una, para que la última sea la que queda. */
function send(command, args) {
  const result = queue.then(() => invoke(command, args));
  queue = result.catch(() => {});
  return result;
}

/** Manda un cambio y enseña cómo queda todo, con el motivo si algo no se pudo. */
async function change(command, args, message) {
  message.textContent = "";
  try {
    view = await send(command, args);
  } catch (error) {
    message.textContent = error;
    view = await send("view");
  }
  render();
}

// ---------------------------------------------------------------- Piezas

function element(tag, className, ...children) {
  const result = document.createElement(tag);
  if (className) result.className = className;
  result.append(...children);
  return result;
}

const keys = (names) =>
  element("span", "keys", ...names.map((name) => element("kbd", "", name)));

function place(target, zone) {
  for (const [property, value] of [
    ["left", zone.x],
    ["top", zone.y],
    ["width", zone.width],
    ["height", zone.height],
  ]) {
    target.style[property] = `${value * 100}%`;
  }
}

function pane(className, zone) {
  const target = element("div", className);
  place(target, zone);
  return target;
}

/** Una pantalla con la ventana en su sitio y, apagadas, las que ya estaban. */
const screen = (zone, others) =>
  element(
    "div",
    "screen",
    ...others.map((other) => pane("window other", other)),
    pane("window", zone),
  );

const seconds = (milliseconds) => (milliseconds / 1000).toFixed(3).replace(".", ",");

// ---------------------------------------------------------------- Secciones

const PAGES = ["ajustes", "guia"];

function open(page) {
  for (const name of PAGES) {
    const selected = name === page;
    $(name).hidden = !selected;
    $(`tab-${name}`).setAttribute("aria-selected", selected);
    $(`tab-${name}`).tabIndex = selected ? 0 : -1;
  }
  scrollTo(0, 0);
}

for (const name of PAGES) {
  const tab = $(`tab-${name}`);
  tab.addEventListener("click", () => open(name));
  tab.addEventListener("keydown", (event) => {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    const other = PAGES.find((page) => page !== name);
    open(other);
    $(`tab-${other}`).focus();
  });
}

// ---------------------------------------------------------------- Permiso

function renderPermission() {
  // En Windows no hace falta ninguno.
  const missing = view.permitted === false;
  $("permission").hidden = !missing;
  $("try").hidden = missing;
  $("permission-steps").textContent = info.permissionSteps;
}

$("permission-ask").addEventListener("click", () => send("ask_for_permission"));

// ---------------------------------------------------------------- Tiempo

const slider = $("time-slider");
const field = $("time-field");

function showTime(milliseconds) {
  const { minTimeoutMs: min, maxTimeoutMs: max } = info;
  slider.value = milliseconds;
  slider.style.setProperty("--ratio", (milliseconds - min) / (max - min));
  slider.setAttribute("aria-valuetext", `${seconds(milliseconds)} segundos`);
  field.value = seconds(milliseconds);
}

const setTime = (milliseconds) =>
  change("set_timeout", { milliseconds }, $("time-message"));

// Al arrastrar se ve el valor; al soltar se aplica.
slider.addEventListener("input", () => showTime(slider.valueAsNumber));
slider.addEventListener("change", () => setTime(slider.valueAsNumber));

field.addEventListener("change", () => {
  const value = Number(field.value.trim().replace(",", "."));
  if (field.value.trim() === "" || !Number.isFinite(value)) {
    showTime(view.timeoutMs);
    return;
  }
  const { minTimeoutMs: min, maxTimeoutMs: max } = info;
  setTime(Math.min(max, Math.max(min, Math.round(value * 1000))));
});
field.addEventListener("keydown", (event) => {
  if (event.key === "Enter") field.blur();
  if (event.key === "Escape") {
    showTime(view.timeoutMs);
    field.blur();
  }
});
field.addEventListener("focus", () => field.select());

$("time-reset").addEventListener("click", () => setTime(info.defaultTimeoutMs));

// ---------------------------------------------------------------- Cuadrícula

const grids = document.getElementsByName("grid");

for (const input of grids) {
  input.addEventListener("change", () =>
    change("set_grid_mode", { mode: input.value }, $("grid-message")),
  );
}

function renderGrid() {
  for (const input of grids) input.checked = input.value === view.gridMode;
  $("grid-auto").textContent = view.screen.wide
    ? "Ultrawide en las pantallas muy anchas, como esta. Normal en las demás."
    : "Ultrawide en las pantallas muy anchas. Normal en las demás, como esta.";
  document.documentElement.style.setProperty("--aspect", view.screen.aspect);
}

/** Al pasar a otra pantalla pueden cambiar la cuadrícula y la forma de los dibujos. */
async function checkScreen() {
  const { wide, aspect } = await send("screen");
  if (recording || (view.screen.wide === wide && view.screen.aspect === aspect)) return;
  view = await send("view");
  renderGrid();
  renderGuide();
}

let moved;
function onMove() {
  clearTimeout(moved);
  moved = setTimeout(checkScreen, 300);
}

// ---------------------------------------------------------------- Atajos

const MODIFIERS = ["Ctrl", "Alt", "Shift", "Meta"];
const rows = new Map();
/** Acción cuyo atajo se está grabando. */
let recording = null;
/** Hay modificadores pulsados y todavía no ha llegado ninguna otra tecla. */
let waiting = false;

function createRows() {
  for (const { action, name } of view.shortcuts) {
    const button = element("button", "combination");
    const message = element("p", "message");
    message.setAttribute("role", "alert");
    button.addEventListener("click", () =>
      recording === action ? stopRecording() : startRecording(action),
    );
    $("shortcuts").append(element("li", "", element("span", "name", name), button, message));
    rows.set(action, { button, message });
  }
}

function renderShortcuts() {
  for (const { action, name, keys: names, taken } of view.shortcuts) {
    const { button, message } = rows.get(action);
    if (recording === action) continue;
    button.className = taken ? "combination taken" : "combination";
    button.replaceChildren(keys(names));
    button.setAttribute("aria-label", `${name}: ${names.join(" + ")}. Cambiar`);
    message.textContent = taken ? "La usa otro programa, así que no funciona. Elige otra." : "";
  }
  $("shortcuts-reset").hidden = view.shortcuts.every((shortcut) => shortcut.original);
}

async function startRecording(action) {
  await stopRecording();
  recording = action;
  const { button, message } = rows.get(action);
  button.className = "combination recording";
  message.textContent = "";
  showHeld([]);
  await send("pause_shortcuts");
}

async function stopRecording() {
  if (!recording) return;
  recording = null;
  view = await send("resume_shortcuts");
  render();
}

/** Enseña los modificadores que ya están pulsados. */
function showHeld(held) {
  const { button } = rows.get(recording);
  const text = "Pulsa la combinación nueva";
  button.replaceChildren(held.length ? keys([...held, "…"]) : text);
  button.setAttribute("aria-label", `${text}. Escape para cancelar`);
}

const heldBy = (event) => {
  // AltGr es Ctrl + Alt, y el navegador lo cuenta aparte.
  const altGr = event.getModifierState("AltGraph");
  return [event.ctrlKey || altGr, event.altKey || altGr, event.shiftKey, event.metaKey];
};

function keyName({ code, key, keyCode }) {
  // Letras y números, por lo que pone en la tecla: cambian de sitio entre teclados.
  if (keyCode >= 65 && keyCode <= 90) return `Key${String.fromCharCode(keyCode)}`;
  if (keyCode >= 48 && keyCode <= 57) return `Digit${keyCode - 48}`;
  // El teclado numérico sin Bloq Num son flechas, Inicio, Fin…
  return code.startsWith("Numpad") && key.length > 1 ? key : code;
}

addEventListener(
  "keydown",
  async (event) => {
    if (!recording) return;
    event.preventDefault();
    event.stopPropagation();
    if (event.repeat) return;
    const action = recording;
    const held = heldBy(event);
    waiting = ["Control", "Alt", "AltGraph", "Shift", "Meta"].includes(event.key);
    if (waiting) {
      showHeld(info.modifiers.filter((_, index) => held[index]));
      return;
    }
    if (event.key === "Escape") {
      stopRecording();
      return;
    }
    const shortcut = [...MODIFIERS.filter((_, index) => held[index]), keyName(event)].join("+");
    const { message } = rows.get(action);
    try {
      view = await send("set_shortcut", { action, shortcut });
      if (recording === action) recording = null;
      render();
      $("shortcuts-message").textContent = "";
    } catch (error) {
      if (recording !== action) return;
      message.textContent = error;
      showHeld([]);
    }
  },
  true,
);
addEventListener("keyup", (event) => {
  if (!recording) return;
  const held = heldBy(event);
  showHeld(info.modifiers.filter((_, index) => held[index]));
  if (!waiting || held.some(Boolean)) return;
  // Una combinación que ya tiene otro programa solo le llega a él.
  waiting = false;
  rows.get(recording).message.textContent =
    "Si la pulsas y no pasa nada, la usa otro programa o el sistema. Elige otra.";
});
addEventListener("blur", stopRecording);
addEventListener("pointerdown", (event) => {
  if (recording && !rows.get(recording).button.contains(event.target)) stopRecording();
});

$("shortcuts-reset").addEventListener("click", () =>
  change("reset_shortcuts", {}, $("shortcuts-message")),
);

// ---------------------------------------------------------------- General

function renderGeneral() {
  const { administrator, canBeAdministrator, isAdministrator } = view;
  $("animated").checked = view.animated;
  $("animated-help").textContent = view.systemAnimates
    ? "Las ventanas se deslizan hasta su sitio. Las que tardan en redibujarse saltan."
    : info.systemSettings
      ? "En macOS está activado «Reducir movimiento», así que ahora no se verán."
      : "Windows tiene las animaciones desactivadas, así que ahora no se verán.";
  $("at-login").checked = view.atLogin;
  $("try-at-login").checked = view.atLogin;
  // En un Mac no existe.
  $("administrator").closest("li").hidden = administrator === undefined;
  $("administrator").checked = administrator;
  $("administrator").disabled = !canBeAdministrator && !administrator;
  $("administrator-help").textContent =
    !canBeAdministrator && !administrator
      ? "Disponible con el programa instalado y una cuenta de administrador."
      : isAdministrator && !administrator
        ? "Dejará de hacerlo la próxima vez que se abra."
        : "Como el Administrador de tareas. Windows te pedirá permiso una sola vez.";
}

$("animated").addEventListener("change", (event) =>
  change("set_animated", { animated: event.target.checked }, $("general-message")),
);

async function setStartup(atLogin, administrator) {
  const inputs = ["at-login", "try-at-login", "administrator"].map($);
  for (const input of inputs) input.disabled = true;
  const order = { atLogin, administrator };
  await change("set_startup", order, $("general-message"));
  for (const input of inputs) input.disabled = false;
  renderGeneral();
}

for (const id of ["at-login", "try-at-login"]) {
  $(id).addEventListener("change", (event) =>
    setStartup(event.target.checked, view.administrator),
  );
}
$("administrator").addEventListener("change", (event) =>
  setStartup(view.atLogin, event.target.checked),
);

// ---------------------------------------------------------------- Guía

/** Sustituye en un texto las teclas entre corchetes por su dibujo. */
function withKeys(target, parts) {
  target.replaceChildren(...parts.map((part) => (Array.isArray(part) ? keys(part) : part)));
}

function renderGuide() {
  const combination = Object.fromEntries(view.shortcuts.map((item) => [item.action, item.keys]));
  const arrows = [combination.right, combination.left];
  const held = arrows[0].slice(0, -1);
  // Si todos comparten los modificadores, basta con enseñar la última tecla.
  const shared = Object.values(combination).every(
    (names) => names.slice(0, -1).join() === held.join(),
  );
  const short = (action) => (shared ? combination[action].slice(-1) : combination[action]);

  $("try-title").textContent = info.firstTime ? "Ya está en marcha" : "Pruébalo aquí";
  withKeys(
    $("try-text"),
    shared
      ? [
          "Prueba con esta misma ventana. Mantén ",
          held,
          " y pulsa ",
          short("right"),
          " y después ",
          short("left"),
          ".",
        ]
      : [
          "Prueba con esta misma ventana. Pulsa ",
          combination.right,
          " y después ",
          combination.left,
          ".",
        ],
  );
  $("try-login").hidden = !info.firstTime;

  withKeys($("chain-text"), [
    shared ? "Mantén " : "Cada flecha",
    ...(shared ? [held, " y ve pulsando flechas. Cada una"] : []),
    ` parte de donde dejó la ventana la anterior. Si pasa más de ${seconds(view.timeoutMs)} s, ` +
      "la siguiente empieza de nuevo. Todo ocurre en la pantalla donde está la ventana.",
  ]);

  $("sections").replaceChildren(
    ...view.guide.map(({ title, text, examples }) =>
      element(
        "section",
        "card",
        element("h2", "", title),
        element("p", "", text),
        ...examples.map((steps) =>
          element(
            "ol",
            "steps",
            ...steps.map(({ actions, zone, others }) =>
              element(
                "li",
                "",
                element("span", "presses", ...actions.map((action) => keys(short(action)))),
                screen(zone, others),
                element("span", "", zone.name),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

function showOutcome({ zone, message }) {
  const target = $("live").firstElementChild;
  $("live-text").textContent = zone ? zone.name : message;
  target.hidden = !zone;
  if (zone) place(target, zone);
}

// ---------------------------------------------------------------- Inicio

function render() {
  renderPermission();
  showTime(view.timeoutMs);
  $("time-reset").hidden = view.timeoutMs === info.defaultTimeoutMs;
  renderGrid();
  renderShortcuts();
  renderGeneral();
  renderGuide();
}

async function start() {
  [info, view] = await Promise.all([invoke("info"), invoke("view")]);
  slider.min = info.minTimeoutMs;
  slider.max = info.maxTimeoutMs;
  $("time-min").textContent = `${seconds(info.minTimeoutMs)} s`;
  $("time-max").textContent = `${seconds(info.maxTimeoutMs)} s`;
  $("time-reset").textContent = `Volver a ${seconds(info.defaultTimeoutMs)} s`;
  $("version").textContent = info.version;
  createRows();
  render();
  open(location.hash === "#guia" ? "guia" : "ajustes");
  addEventListener("contextmenu", (event) => {
    if (event.target !== field) event.preventDefault();
  });
  await listen("page", ({ payload }) => open(payload));
  await listen("outcome", ({ payload }) => showOutcome(payload));
  await listen("tauri://move", onMove);
  await listen("permission", async () => {
    view = await send("view");
    render();
  });
  await send("ready");
}

start();
