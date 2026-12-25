const ALLOWED_REQ_HEADERS = {
  referer: 'Referer',
  origin: 'Origin',
  'user-agent': 'User-Agent',
  cookie: 'Cookie',
  'accept-language': 'Accept-Language',
};

const SKIP_HOST_RE =
  /(^|\.)(googlevideo\.com|ytimg\.com|doubleclick\.net|googlesyndication\.com|googletagmanager\.com|google-analytics\.com|challenges\.cloudflare\.com|recaptcha\.net|hcaptcha\.com|adangle\.online|imasdk\.googleapis\.com|fbcdn\.net|cdninstagram\.com|tiktokcdn(?:-us|-eu)?\.com|tiktokv\.com|sndcdn\.com)$/i;

const STATIC_EXT_RE =
  /\.(?:ts|m4s|m4f|vtt|srt|ass|ssa|jpg|jpeg|png|webp|gif|svg|js|mjs|css|woff2?|ttf|ico|json|xml|key)$/i;

const reqHeaders = new Map();
const tabMedia = new Map();
const tabOrigins = new Map();

function pruneReqHeaders(now) {
  for (const [id, entry] of reqHeaders) {
    if (now - entry.ts > 45_000) reqHeaders.delete(id);
  }
  while (reqHeaders.size > 400) {
    const oldest = reqHeaders.keys().next().value;
    if (oldest === undefined) break;
    reqHeaders.delete(oldest);
  }
}

function getHeader(headers, name) {
  if (!headers) return '';
  const target = name.toLowerCase();
  for (const h of headers) {
    if (h.name && h.name.toLowerCase() === target) return h.value || '';
  }
  return '';
}

function parseTotalBytes(headers) {
  const range = getHeader(headers, 'content-range');
  if (range) {
    const m = range.match(/\/(\d+)$/);
    if (m) return Number(m[1]) || 0;
  }
  const len = getHeader(headers, 'content-length');
  return len ? Number(len) || 0 : 0;
}

function formatSize(bytes) {
  if (!bytes || bytes <= 0) return '';
  if (bytes >= 1_073_741_824) return (bytes / 1_073_741_824).toFixed(2) + ' GB';
  if (bytes >= 1_048_576) return Math.round(bytes / 1_048_576) + ' MB';
  return Math.max(1, Math.round(bytes / 1024)) + ' KB';
}

function extractResHint(rawUrl) {
  const m = rawUrl.match(/(?:^|[^0-9])(2160|1440|1080|720|480|360)p?(?:[^0-9]|$)/i);
  if (!m) return '';
  const hit = rawUrl.match(/(?:^|[/_?&=-])(2160|1440|1080|720|480|360)p(?=[/_?&=-]|$)/i);
  return hit ? hit[1] + 'p' : '';
}

function stripHash(rawUrl) {
  try {
    const u = new URL(rawUrl);
    u.hash = '';
    return u.href;
  } catch {
    return rawUrl;
  }
}

function pageKey(rawUrl) {
  try {
    const u = new URL(rawUrl);
    return u.origin + u.pathname + u.search;
  } catch {
    return rawUrl || '';
  }
}

function updateBadge(tabId, count) {
  if (!chrome.action?.setBadgeText || tabId < 0) return;
  try {
    chrome.action.setBadgeText({ tabId, text: count > 0 ? String(count) : '' });
    if (count > 0 && chrome.action.setBadgeBackgroundColor) {
      chrome.action.setBadgeBackgroundColor({ tabId, color: '#8b5cf6' });
    }
  } catch {}
}

function persistTab(tabId, list) {
  if (!chrome.storage?.session) return;
  try {
    chrome.storage.session.set({ ['tab_' + tabId]: list }).catch(() => {});
  } catch {}
}

function clearTab(tabId) {
  tabMedia.delete(tabId);
  tabOrigins.delete(tabId);
  updateBadge(tabId, 0);
  if (chrome.storage?.session) {
    try {
      chrome.storage.session.remove('tab_' + tabId).catch(() => {});
    } catch {}
  }
}

async function getTabList(tabId) {
  if (tabMedia.has(tabId)) return tabMedia.get(tabId);
  if (chrome.storage?.session) {
    try {
      const key = 'tab_' + tabId;
      const stored = await chrome.storage.session.get(key);
      if (Array.isArray(stored[key])) {
        tabMedia.set(tabId, stored[key]);
        return stored[key];
      }
    } catch {}
  }
  return [];
}

function classifyMedia(details, headers, totalBytes) {
  let u;
  try {
    u = new URL(details.url);
  } catch {
    return null;
  }
  if (!/^https?:$/.test(u.protocol) || u.username || u.password) return null;
  if (SKIP_HOST_RE.test(u.hostname)) return null;

  const p = u.pathname.toLowerCase();
  const q = u.search.toLowerCase();
  const ctype = getHeader(headers, 'content-type').split(';')[0].trim().toLowerCase();

  const isHlsContentType = ctype.includes('mpegurl');
  const isDashContentType = ctype.includes('dash+xml');
  const isSubtitlePlaylist = /(?:sub|subtitle|caption|vtt|cc)[^/]*\.m3u8/i.test(p);

  const isHlsUrl =
    !isSubtitlePlaylist &&
    (/\.m3u8(?:$|[/?#])/i.test(p) ||
      /(?:^|[?&])[^=]*=[^&]*\.m3u8/i.test(q) ||
      /[?&](?:type|format)=m3u8\b/i.test(q));
  const isHlsTxt =
    !isSubtitlePlaylist &&
    (!ctype || ctype === 'text/plain' || ctype === 'application/octet-stream') &&
    totalBytes <= 2_097_152 &&
    (/(?:master|playlist|index|manifest|chunklist)[^/]*\.txt$/i.test(p) ||
      /\/hls\/[^?]*\.txt$/i.test(p));

  if ((isHlsContentType && !isSubtitlePlaylist) || isHlsUrl || isHlsTxt) {
    const isMaster = /(?:master|playlist|manifest|index)/i.test(p);
    return {
      kind: 'Video',
      mediaType: 'HLS',
      score: isMaster ? 4 : 3,
      bytes: totalBytes,
      host: u.hostname,
      url: stripHash(u.href),
    };
  }

  const isDashUrl = /\.mpd(?:$|[/?#])/i.test(p);
  if (isDashContentType || isDashUrl) {
    return {
      kind: 'Video',
      mediaType: 'DASH',
      score: 3,
      bytes: totalBytes,
      host: u.hostname,
      url: stripHash(u.href),
    };
  }

  if (STATIC_EXT_RE.test(p)) return null;

  const isVideoMime =
    ctype.startsWith('video/') &&
    ctype !== 'video/mp2t' &&
    ctype !== 'video/iso.segment';
  const isOctet =
    !ctype || ctype === 'application/octet-stream' || ctype === 'binary/octet-stream';
  const isVideoExt = /\.(?:mp4|webm|m4v|mov|mkv)$/i.test(p);

  if (
    (isVideoMime && (totalBytes === 0 || totalBytes >= 200_000)) ||
    (isOctet &&
      ((isVideoExt && (totalBytes === 0 || totalBytes >= 200_000)) ||
        (details.statusCode === 206 && totalBytes >= 1_048_576)))
  ) {
    return {
      kind: 'Video',
      mediaType: 'Video',
      score: 2,
      bytes: totalBytes,
      host: u.hostname,
      url: stripHash(u.href),
    };
  }

  const isAudioExt = /\.(?:mp3|m4a|ogg|flac|wav|opus|aac)$/i.test(p);
  if (
    ctype.startsWith('audio/') &&
    !isHlsContentType &&
    ((totalBytes === 0 && isAudioExt) || totalBytes >= 150_000)
  ) {
    return {
      kind: 'Audio',
      mediaType: 'Audio',
      score: 1,
      bytes: totalBytes,
      host: u.hostname,
      url: stripHash(u.href),
    };
  }

  return null;
}

function addWebRequestListener(eventObj, listener, filter, specs) {
  try {
    eventObj.addListener(listener, filter, specs);
  } catch {
    eventObj.addListener(
      listener,
      filter,
      specs.filter(s => s !== 'extraHeaders')
    );
  }
}

if (chrome.webRequest?.onBeforeSendHeaders) {
  addWebRequestListener(
    chrome.webRequest.onBeforeSendHeaders,
    details => {
      if (details.tabId < 0 || !details.requestHeaders) return;
      const captured = {};
      for (const h of details.requestHeaders) {
        const key = h.name ? ALLOWED_REQ_HEADERS[h.name.toLowerCase()] : null;
        if (key && h.value) captured[key] = h.value;
      }
      const now = Date.now();
      pruneReqHeaders(now);
      reqHeaders.set(details.requestId, { headers: captured, ts: now });
    },
    { urls: ['http://*/*', 'https://*/*'] },
    ['requestHeaders', 'extraHeaders']
  );
}

if (chrome.webRequest?.onHeadersReceived) {
  addWebRequestListener(
    chrome.webRequest.onHeadersReceived,
    details => {
      if (details.tabId < 0) return;
      const reqEntry = reqHeaders.get(details.requestId);
      reqHeaders.delete(details.requestId);
      if (details.statusCode < 200 || details.statusCode >= 300) return;

      const totalBytes = parseTotalBytes(details.responseHeaders);
      const hit = classifyMedia(details, details.responseHeaders, totalBytes);
      if (!hit) return;

      const headers = reqEntry?.headers || {};
      const item = {
        kind: hit.kind,
        url: hit.url,
        mediaType: hit.mediaType,
        score: hit.score,
        bytes: hit.bytes,
        sizeText: formatSize(hit.bytes),
        res: extractResHint(hit.url),
        host: hit.host,
        headers,
        referrer: headers.Referer || details.initiator || details.originUrl || details.documentUrl || null,
        ts: Date.now(),
      };

      const existing = tabMedia.get(details.tabId) || [];
      const map = new Map(existing.map(x => [x.url, x]));
      const prev = map.get(item.url);
      if (prev) {
        map.set(item.url, {
          ...prev,
          ...item,
          bytes: Math.max(prev.bytes || 0, item.bytes || 0),
          sizeText: item.sizeText || prev.sizeText,
          headers: Object.keys(item.headers).length ? item.headers : prev.headers,
          referrer: item.referrer || prev.referrer,
        });
      } else {
        map.set(item.url, item);
      }

      const sorted = [...map.values()]
        .sort((a, b) => {
          if (b.score !== a.score) return b.score - a.score;
          if (a.mediaType === 'Video' && b.mediaType === 'Video' && b.bytes !== a.bytes) {
            return (b.bytes || 0) - (a.bytes || 0);
          }
          return (b.ts || 0) - (a.ts || 0);
        })
        .slice(0, 25);

      tabMedia.set(details.tabId, sorted);
      persistTab(details.tabId, sorted);
      updateBadge(details.tabId, sorted.length);
    },
    { urls: ['http://*/*', 'https://*/*'] },
    ['responseHeaders', 'extraHeaders']
  );
}

chrome.tabs?.onRemoved?.addListener(tabId => {
  clearTab(tabId);
});

chrome.tabs?.onUpdated?.addListener((tabId, changeInfo) => {
  if (!changeInfo.url) return;
  const next = pageKey(changeInfo.url);
  const prev = tabOrigins.get(tabId);
  if (prev && prev !== next) {
    clearTab(tabId);
  }
  tabOrigins.set(tabId, next);
});

function compareSemver(a, b) {
  const pa = String(a || '').split('.').map(n => parseInt(n, 10) || 0);
  const pb = String(b || '').split('.').map(n => parseInt(n, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length, 3); i++) {
    const va = pa[i] || 0;
    const vb = pb[i] || 0;
    if (va !== vb) return va > vb ? 1 : -1;
  }
  return 0;
}

function checkExtensionUpdate() {
  return new Promise(resolve => {
    chrome.runtime.sendNativeMessage('com.lofy.download', { type: 'version' }, async reply => {
      if (chrome.runtime.lastError || !reply?.ok || !reply.message) {
        resolve({ updateAvailable: null });
        return;
      }
      const remoteVer = String(reply.message).trim();
      const localVer = chrome.runtime.getManifest().version;
      if (compareSemver(remoteVer, localVer) > 0) {
        try {
          const { autoReloadedVersion } = await chrome.storage.local.get('autoReloadedVersion');
          if (autoReloadedVersion !== remoteVer) {
            await chrome.storage.local.set({ autoReloadedVersion: remoteVer });
            chrome.runtime.reload();
            resolve({ updateAvailable: remoteVer, reloading: true });
            return;
          }
        } catch {}
        resolve({ updateAvailable: remoteVer });
        return;
      }
      resolve({ updateAvailable: null });
    });
  });
}

chrome.runtime.onStartup?.addListener(() => {
  checkExtensionUpdate().catch(() => {});
});

chrome.runtime.onInstalled?.addListener(() => {
  const localVer = chrome.runtime.getManifest().version;
  chrome.storage.local.get('autoReloadedVersion').then(r => {
    if (r?.autoReloadedVersion && compareSemver(localVer, r.autoReloadedVersion) >= 0) {
      chrome.storage.local.remove('autoReloadedVersion').catch(() => {});
    }
  }).catch(() => {});
});

chrome.runtime.onMessage.addListener((msg, sender, respond) => {
  if (sender.id !== chrome.runtime.id) return;
  if (msg.type === 'checkUpdate') {
    checkExtensionUpdate().then(respond, () => respond({ updateAvailable: null }));
    return true;
  }
  if (msg.type === 'captured') {
    const tabId = Number(msg.tabId);
    if (!Number.isInteger(tabId) || tabId < 0) {
      respond([]);
      return;
    }
    getTabList(tabId).then(respond, () => respond([]));
    return true;
  }
  if (msg.type === 'ping') send('ping');
  else if (msg.type === 'send' && msg.order) send(msg.order);
  else return;
  function send(order) {
    if (order !== 'ping' && order.kind !== 'Image') {
      let u;
      try {
        u = new URL(order.url);
      } catch {
        respond({ ok: false, message: 'Invalid video URL.' });
        return;
      }
      if (
        /(^|\.)instagram\.com$/i.test(u.hostname) &&
        /^\/(?:[\w.]+\/)?reels?(?:\/|$)/i.test(u.pathname) &&
        !/^\/(?:share\/)?reel\/[\w-]{5,64}\/?$/.test(u.pathname)
      ) {
        respond({ ok: false, message: 'Choose a Reel first.' });
        return;
      }
      const short =
        (/^(vm|vt)\.tiktok\.com$/i.test(u.hostname) && /^\/[\w-]+\/?$/.test(u.pathname)) ||
        (/^(www\.)?tiktok\.com$/i.test(u.hostname) && /^\/t\/[\w-]+\/?$/.test(u.pathname));
      if (
        !short &&
        /(^|\.)tiktok\.com$/i.test(u.hostname) &&
        !/^\/@[\w.-]+\/video\/\d{15,22}\/?$/.test(u.pathname)
      ) {
        respond({ ok: false, message: 'Open this TikTok video first.' });
        return;
      }
    }
    chrome.runtime.sendNativeMessage(
      'com.lofy.download',
      order === 'ping' ? { type: 'appearance' } : order,
      reply => {
        const err = chrome.runtime.lastError;
        respond(
          err
            ? { ok: false, message: 'Run Connect.cmd, then reopen this panel.' }
            : reply || { ok: false, message: 'Desktop did not reply.' }
        );
      }
    );
  }
  return true;
});
