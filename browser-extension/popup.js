const BRIDGE_PORTS = [41937, 41938, 41939, 41940, 41941];
const AUTH_MARKERS = new Set([
  "SAPISID",
  "__Secure-3PAPISID",
  "__Secure-1PAPISID",
  "SID",
  "__Secure-3PSID",
  "LOGIN_INFO",
]);

const ytDot = document.getElementById("yt-dot");
const ytDetail = document.getElementById("yt-detail");
const appDot = document.getElementById("app-dot");
const appDetail = document.getElementById("app-detail");
const messageBox = document.getElementById("message-box");
const connectBtn = document.getElementById("connect-btn");
const openYtmBtn = document.getElementById("open-ytm-btn");
const refreshBtn = document.getElementById("refresh-btn");

let detectedPort = null;
let detectedCookieHeader = null;
let busy = false;

function showMessage(kind, text) {
  messageBox.className = `message ${kind}`;
  messageBox.textContent = text;
}

function hideMessage() {
  messageBox.className = "message hidden";
  messageBox.textContent = "";
}

function setDot(el, state) {
  el.className = `dot ${state}`;
}

function updateConnectButton() {
  connectBtn.disabled = busy || !detectedPort || !detectedCookieHeader;
}

/**
 * Collects all YouTube / YouTube Music cookies for the current window's cookie store,
 * deduplicating by cookie name (preferring .youtube.com domain so www.youtube.com & music.youtube.com match).
 */
async function readYoutubeCookies() {
  const [musicCookies, wwwCookies] = await Promise.all([
    chrome.cookies.getAll({ url: "https://music.youtube.com" }),
    chrome.cookies.getAll({ url: "https://www.youtube.com" }),
  ]);

  const byName = new Map();
  // Insert www cookies first, then music cookies (preferring .youtube.com shared auth cookies)
  for (const c of [...wwwCookies, ...musicCookies]) {
    if (!c.name || c.value === undefined) continue;
    const existing = byName.get(c.name);
    if (!existing) {
      byName.set(c.name, c);
    } else if (c.domain === ".youtube.com" && existing.domain !== ".youtube.com") {
      byName.set(c.name, c);
    }
  }

  let hasAuth = false;
  const pairs = [];
  for (const [name, c] of byName.entries()) {
    if (AUTH_MARKERS.has(name)) {
      hasAuth = true;
    }
    pairs.push(`${name}=${c.value}`);
  }

  return {
    count: pairs.length,
    hasAuth,
    header: pairs.join("; "),
  };
}

async function probeBridgePort(port) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 900);
  try {
    const res = await fetch(`http://127.0.0.1:${port}/status`, {
      method: "GET",
      headers: { "X-YTM-Bridge": "1" },
      signal: controller.signal,
    });
    if (!res.ok) return null;
    const data = await res.json();
    if (data && data.ok && data.app === "ytmusic-material") {
      return port;
    }
    return null;
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

async function findActiveBridge() {
  for (const port of BRIDGE_PORTS) {
    const found = await probeBridgePort(port);
    if (found) return found;
  }
  return null;
}

async function refreshState() {
  hideMessage();
  detectedPort = null;
  detectedCookieHeader = null;

  setDot(ytDot, "");
  ytDetail.textContent = "Comprobando cookies…";
  setDot(appDot, "");
  appDetail.textContent = "Buscando app local…";
  updateConnectButton();

  const [cookieRes, portRes] = await Promise.all([
    readYoutubeCookies().catch((err) => ({ error: String(err) })),
    findActiveBridge(),
  ]);

  if (cookieRes.error) {
    setDot(ytDot, "err");
    ytDetail.textContent = "No se pudieron leer las cookies del navegador.";
  } else if (!cookieRes.hasAuth) {
    setDot(ytDot, "warn");
    ytDetail.textContent = "Sin sesión activa. Inicia sesión en music.youtube.com.";
  } else {
    setDot(ytDot, "ok");
    ytDetail.textContent = `Sesión detectada (${cookieRes.count} cookies listas)`;
    detectedCookieHeader = cookieRes.header;
  }

  if (portRes) {
    detectedPort = portRes;
    setDot(appDot, "ok");
    appDetail.textContent = `Esperando conexión en puerto ${portRes}`;
  } else {
    setDot(appDot, "warn");
    appDetail.textContent = "Abre la app → Cuenta → «Conectar con extensión»";
  }

  updateConnectButton();
}

connectBtn.addEventListener("click", async () => {
  if (busy || !detectedPort || !detectedCookieHeader) return;

  busy = true;
  connectBtn.textContent = "Validando con YouTube Music…";
  updateConnectButton();
  hideMessage();

  try {
    const res = await fetch(`http://127.0.0.1:${detectedPort}/cookies`, {
      method: "POST",
      headers: {
        "Content-Type": "application/json",
        "X-YTM-Bridge": "1",
      },
      body: JSON.stringify({
        cookie: detectedCookieHeader,
        source: "music.youtube.com",
      }),
    });

    const data = await res.json().catch(() => ({}));
    if (res.ok && data.ok) {
      setDot(appDot, "ok");
      appDetail.textContent = "Sesión guardada correctamente";
      showMessage(
        "ok",
        "¡Listo! Tu sesión se conectó en YouTube Music Desktop y tu biblioteca ya se está sincronizando."
      );
      detectedPort = null;
      connectBtn.textContent = "Conectado ✓";
    } else {
      showMessage(
        "err",
        data.error || "La app rechazó las cookies. Recarga music.youtube.com e inténtalo de nuevo."
      );
      connectBtn.textContent = "Conectar sesión en 1 clic";
    }
  } catch {
    showMessage(
      "err",
      "No se pudo comunicar con la app local. Verifica que siga esperando conexión."
    );
    connectBtn.textContent = "Conectar sesión en 1 clic";
  } finally {
    busy = false;
    updateConnectButton();
  }
});

openYtmBtn.addEventListener("click", () => {
  chrome.tabs.create({ url: "https://music.youtube.com" });
});

refreshBtn.addEventListener("click", () => {
  connectBtn.textContent = "Conectar sesión en 1 clic";
  refreshState();
});

refreshState();
