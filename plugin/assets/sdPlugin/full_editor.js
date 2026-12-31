const params = new URLSearchParams(window.location.search);
const TOKEN = params.get("token") || "";
let CTX = params.get("ctx") || "";
let activeInstances = [];
let lastSwitcherFp = "";

const ACTION_GROUP = "com.wewill.vban.group";
const ACTION_SOURCE = "com.wewill.vban.source";
const ACTION_NAVIGATOR = "com.wewill.vban.navigator";
const ACTION_COMPANION = "com.wewill.vban.companion";
const ACTION_SELECTOR = "com.wewill.vban.selector";
const ACTION_MUTETOGGLE = "com.wewill.vban.mutetoggle";
const ACTION_MASTER = "com.wewill.vban.master";
const ACTION_MULTIMETER_KEY = "com.wewill.vban.multimeter.key";
const ACTION_MULTIMETER_KNOB = "com.wewill.vban.multimeter.knob";
const ACTION_CAPTURE_ACTIVE = "com.wewill.vban.captureactive";

let state = null;
let currentSettings = {};
let cachedGroups = [];
let currentAction = "";
let previewZoom = 2;
let searchQuery = "";
let lastTreeFp = "";
let lastOrderFp = "";
let dragIndex = -1;
let saveTimer = null;
const MAX_KEY_METER_ITEMS = 6;

function normalizeClickTargets() {
  if (Array.isArray(currentSettings.clickTargets)) return;
  if (currentSettings.clickTargetId) {
    currentSettings.clickTargets = [{
      type: currentSettings.clickTargetType || "source",
      id: currentSettings.clickTargetId,
      name: currentSettings.clickTargetName || ""
    }];
  } else {
    currentSettings.clickTargets = [];
  }
}

function updateItemsHeaderTitle() {
  const title = document.getElementById("itemsCardTitle");
  if (!title) return;
  if (currentAction === ACTION_MULTIMETER_KEY) {
    const cnt = (currentSettings.selectedItems || []).length;
    const layoutHint = (currentSettings.layoutMode === "spacious" && cnt > 3) ? " · Stacked shows first 3" : "";
    title.innerText = `Selected Audio Sources & Groups (${cnt}/${MAX_KEY_METER_ITEMS}${layoutHint})`;
  } else {
    title.innerText = "Selected Audio Sources & Groups";
  }
}

function isMultiMeter() {
  return currentAction === ACTION_MULTIMETER_KEY || currentAction === ACTION_MULTIMETER_KNOB;
}

function apiUrl(path, overrideCtx) {
  return `${path}?token=${encodeURIComponent(TOKEN)}&ctx=${encodeURIComponent(overrideCtx !== undefined ? overrideCtx : CTX)}`;
}

function refreshSwitcherThumbs() {
  const bar = document.getElementById("switcherBar");
  if (!bar) return;
  bar.querySelectorAll("img[data-sw-ctx]").forEach(img => {
    const nextSrc = `${apiUrl("/api/preview", img.getAttribute("data-sw-ctx"))}&t=${Date.now()}`;
    const loader = new Image();
    loader.onload = () => { img.src = nextSrc; };
    loader.src = nextSrc;
  });
}

async function loadInstances() {
  try {
    const res = await fetch(`${"/api/instances"}?token=${encodeURIComponent(TOKEN)}`, { cache: "no-store" });
    if (!res.ok) return;
    const data = await res.json();
    activeInstances = data.instances || [];
    const cnt = document.getElementById("switcherCount");
    if (cnt) cnt.innerText = `${activeInstances.length} controls · Click any to edit in this tab`;
    if ((!CTX || !activeInstances.some(i => i.context === CTX)) && activeInstances.length > 0) {
      CTX = activeInstances[0].context;
      const url = new URL(window.location.href);
      url.searchParams.set("ctx", CTX);
      window.history.replaceState({}, "", url.toString());
      renderSwitcherBar();
      loadState(true);
      return;
    }
    const prevFp = lastSwitcherFp;
    renderSwitcherBar();
    if (prevFp === lastSwitcherFp) refreshSwitcherThumbs();
  } catch (e) { }
}

function createSwitcherCard(item) {
  const card = document.createElement("div");
  card.className = "sw-item" + (item.context === CTX ? " active" : "");
  card.setAttribute("data-card-ctx", item.context);
  card.addEventListener("click", () => switchActiveContext(item.context));

  const img = document.createElement("img");
  img.className = "sw-thumb";
  img.setAttribute("data-sw-ctx", item.context);
  img.alt = item.name;
  img.src = `${apiUrl("/api/preview", item.context)}&t=${Date.now()}`;

  const meta = document.createElement("div");
  meta.className = "sw-meta";
  const nm = document.createElement("div");
  nm.className = "sw-name";
  nm.innerText = item.name;
  const sub = document.createElement("div");
  sub.className = "sw-sub";
  const ctrlLbl = item.controller === "Knob" ? "KNOB" : "KEY";
  sub.innerText = item.position ? `${ctrlLbl} · ${item.position}` : ctrlLbl;
  meta.append(nm, sub);

  card.append(img, meta);
  return card;
}

function renderSwitcherBar() {
  const bar = document.getElementById("switcherBar");
  if (!bar) return;
  const fp = activeInstances.map(i => `${i.context}:${i.action}:${i.controller}:${i.position}`).join("|");
  if (fp === lastSwitcherFp) {
    // Toggle active highlight in-place (zero DOM rebuild, zero image flicker/jump)
    bar.querySelectorAll(".sw-item[data-card-ctx]").forEach(card => {
      card.classList.toggle("active", card.getAttribute("data-card-ctx") === CTX);
    });
    return;
  }
  lastSwitcherFp = fp;
  bar.innerHTML = "";

  // Group interacting Navigator + Companion controls together visually so users see they sync
  const isNavPair = (a) => a === ACTION_NAVIGATOR || a === ACTION_COMPANION;
  const navPairItems = activeInstances.filter(i => isNavPair(i.action))
    .sort((a, b) => (a.action === ACTION_NAVIGATOR ? 0 : 1) - (b.action === ACTION_NAVIGATOR ? 0 : 1));
  const standaloneItems = activeInstances.filter(i => !isNavPair(i.action));

  if (navPairItems.length >= 2) {
    const grp = document.createElement("div");
    grp.className = "sw-group";
    const lbl = document.createElement("div");
    lbl.className = "sw-group-lbl";
    lbl.innerText = "↔ Synced · Navigator + Companion";
    const row = document.createElement("div");
    row.className = "sw-group-items";
    navPairItems.forEach(item => row.appendChild(createSwitcherCard(item)));
    grp.append(lbl, row);
    bar.appendChild(grp);
  } else {
    navPairItems.forEach(item => bar.appendChild(createSwitcherCard(item)));
  }

  standaloneItems.forEach(item => bar.appendChild(createSwitcherCard(item)));
}

async function switchActiveContext(newCtx) {
  if (!newCtx || newCtx === CTX) return;
  clearTimeout(saveTimer);
  CTX = newCtx;
  lastTreeFp = "";
  lastOrderFp = "";
  const url = new URL(window.location.href);
  url.searchParams.set("ctx", CTX);
  window.history.replaceState({}, "", url.toString());
  renderSwitcherBar();
  await loadState(true);
}

async function loadState(initial = false) {
  try {
    const res = await fetch(apiUrl("/api/state"), { cache: "no-store" });
    if (!res.ok) return;
    const data = await res.json();
    state = data;
    currentAction = data.action || "";
    cachedGroups = data.groups || [];
    if (initial) {
      currentSettings = data.settings || {};
      configureActionUi();
      syncAllControls();
      renderOrderList();
      renderTree(true);
    } else {
      updateLiveMeters();
      const fp = buildTreeFp(cachedGroups);
      if (fp !== lastTreeFp) {
        renderTree(false);
        populateDropdowns();
      }
    }
    updateConnectionBadge(!!data.isConnected);
    if (data.previewDataUri && initial) {
      updatePreviewFromUri(data.previewDataUri);
    }
  } catch (e) {
    updateConnectionBadge(false);
  }
}

function updateConnectionBadge(online) {
  const pill = document.getElementById("connPill");
  const txt = document.getElementById("connText");
  pill.classList.toggle("online", online);
  txt.innerText = online ? "Connected" : "Offline";
}

function getIsCurrentKnob() {
  if (state && state.controller) return state.controller === "Knob";
  return currentAction === ACTION_MULTIMETER_KNOB || currentAction === ACTION_NAVIGATOR || currentAction === ACTION_SELECTOR;
}

function applyPreviewSize(img) {
  const isKnob = getIsCurrentKnob();
  const baseW = isKnob ? 200 : 100;
  const baseH = isKnob ? 128 : 100;
  // Keep crisp native aspect ratio and never stretch/overflow the 360px preview card
  const stageMaxW = 284;
  const desiredW = baseW * previewZoom;
  const scale = desiredW > stageMaxW ? stageMaxW / baseW : previewZoom;
  img.style.width = `${Math.round(baseW * scale)}px`;
  img.style.height = `${Math.round(baseH * scale)}px`;
}

function updatePreviewFromUri(uri) {
  const img = document.getElementById("previewImg");
  applyPreviewSize(img);
  img.src = uri;
}

function refreshPreviewPng() {
  const img = document.getElementById("previewImg");
  applyPreviewSize(img);
  img.src = `${apiUrl("/api/preview")}&t=${Date.now()}`;
}

function showEl(id, visible) {
  document.getElementById(id)?.classList.toggle("hidden", !visible);
}

function configureActionUi() {
  const realCtrl = state && state.controller ? state.controller.toUpperCase() : "KEYPAD";
  const meta = {
    [ACTION_MULTIMETER_KEY]: ["📊", "Multi Volume Meter (Key)", "KEYPAD"],
    [ACTION_MULTIMETER_KNOB]: ["📈", "Multi Volume Meter (Knob)", "KNOB"],
    [ACTION_NAVIGATOR]: ["🧭", "Navigator Pair (1: Browser)", "KNOB"],
    [ACTION_COMPANION]: ["🎛", "Navigator Pair (2: Vol/Mute)", realCtrl],
    [ACTION_SELECTOR]: ["🎚", "Smart Selector & Edit Knob", "KNOB"],
    [ACTION_MUTETOGGLE]: ["🔇", "Mute Toggle", realCtrl],
    [ACTION_GROUP]: ["📁", "Mixer Group Control", realCtrl],
    [ACTION_SOURCE]: ["🔊", "Audio Source Control", realCtrl],
    [ACTION_MASTER]: ["🔇", "Master Mute All", realCtrl],
    [ACTION_CAPTURE_ACTIVE]: ["🎯", "Capture Active Window Audio", "KEYPAD"]
  }[currentAction] || ["🎛", "WeWill VBAN Action", realCtrl];

  document.getElementById("hdrIcon").innerText = meta[0];
  document.getElementById("hdrTitle").innerText = meta[1];
  document.getElementById("ctrlPill").innerText = meta[2];

  showEl("singleGroupCard", currentAction === ACTION_GROUP || currentAction === ACTION_CAPTURE_ACTIVE);
  showEl("captureActiveCard", currentAction === ACTION_CAPTURE_ACTIVE);

  const linkBanner = document.getElementById("feLinkBanner");
  if (linkBanner) {
    if (currentAction === ACTION_NAVIGATOR) {
      linkBanner.style.display = "block";
      linkBanner.innerHTML = "↔ <strong>Interactive Control:</strong> Works standalone using click gestures, or automatically syncs with any <strong>Companion (2: Volume &amp; Mute)</strong> key or knob placed on your Stream Deck.";
    } else if (currentAction === ACTION_COMPANION) {
      linkBanner.style.display = "block";
      linkBanner.innerHTML = "↔ <strong>Interactive Control:</strong> Automatically interacts with <strong>Navigator (1: Browser)</strong> to display live status, adjust/mute the focused item, or toggle Edit Mode on the Browser knob.";
    } else {
      linkBanner.style.display = "none";
    }
  }
  showEl("singleSourceCard", currentAction === ACTION_SOURCE);
  showEl("navCard", currentAction === ACTION_NAVIGATOR);
  showEl("navGesturesCard", currentAction === ACTION_NAVIGATOR);
  showEl("companionKeyCard", currentAction === ACTION_COMPANION && state.controller === "Keypad");
  showEl("customTitleCard", currentAction === ACTION_MUTETOGGLE);
  showEl("layoutCard", isMultiMeter());
  showEl("keyActionCard", currentAction === ACTION_MULTIMETER_KEY);
  showEl("knobActionCard", currentAction === ACTION_MULTIMETER_KNOB || currentAction === ACTION_SELECTOR || currentAction === ACTION_GROUP || currentAction === ACTION_SOURCE || (currentAction === ACTION_COMPANION && state.controller !== "Keypad"));
  showEl("timeoutField", currentAction === ACTION_MULTIMETER_KNOB || currentAction === ACTION_SELECTOR);
  showEl("itemsCard", isMultiMeter() || currentAction === ACTION_NAVIGATOR || currentAction === ACTION_SELECTOR || currentAction === ACTION_MUTETOGGLE);
  showEl("orderSection", isMultiMeter());

  const isKnob = meta[2] === "KNOB";
  showEl("simPrevBtn", isKnob);
  showEl("simNextBtn", isKnob);
  showEl("simDblBtn", currentAction === ACTION_MULTIMETER_KNOB || currentAction === ACTION_NAVIGATOR);
  showEl("simTplBtn", currentAction === ACTION_NAVIGATOR || currentAction === ACTION_MULTIMETER_KNOB);
  showEl("mmGesturesWrap", currentAction === ACTION_MULTIMETER_KNOB);

  populateDropdowns();
}

function bindSegmented(segId, key, afterFn) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.querySelectorAll("button").forEach(btn => {
    btn.addEventListener("click", () => {
      currentSettings[key] = btn.getAttribute("data-val");
      updateSegmented(segId, currentSettings[key]);
      if (afterFn) afterFn(currentSettings[key]);
      scheduleSave();
    });
  });
}

function updateSegmented(segId, val) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.querySelectorAll("button").forEach(btn => {
    btn.classList.toggle("active", btn.getAttribute("data-val") === String(val));
  });
}

function syncAllControls() {
  updateSegmented("segNavMode", currentSettings.navMode || "tree");
  updateSegmented("segOrientation", currentSettings.orientation || "horizontal");
  updateSegmented("segLayoutMode", currentSettings.layoutMode || "auto");
  updateSegmented("segTextAlign", currentSettings.textAlign || "left");
  updateSegmented("segTruncate", currentSettings.labelTruncateMode || "threeDot");
  updateSegmented("segKeyClick", currentSettings.keyClickBehavior || "muteSelected");
  showEl("specificTargetField", currentSettings.keyClickBehavior === "muteSpecific");

  document.getElementById("chkVolumeTick").checked = currentSettings.showVolumeTick !== false;
  const fsc = currentSettings.labelFontScale || 100;
  document.getElementById("fontScaleRange").value = fsc;
  document.getElementById("fontScaleVal").innerText = fsc + "%";
  const showVolPct = currentSettings.showVolumePercent === true;
  document.getElementById("chkShowVolPct").checked = showVolPct;
  showEl("volPctOptionsWrap", showVolPct);
  updateSegmented("segVolPctPos", currentSettings.volumePercentPosition || "opposite");
  const vfsc = currentSettings.volumePercentFontScale || 100;
  document.getElementById("volFontScaleRange").value = vfsc;
  document.getElementById("volFontScaleVal").innerText = vfsc + "%";
  document.getElementById("timeoutRange").value = currentSettings.editTimeout || 5;
  document.getElementById("timeoutVal").innerText = (currentSettings.editTimeout || 5) + "s";
  document.getElementById("volStepRange").value = currentSettings.volumeStep || 2;
  document.getElementById("volStepVal").innerText = (currentSettings.volumeStep || 2) + "%";
  document.getElementById("customTitleInput").value = currentSettings.customTitle || "";

  document.getElementById("mmSingleClickSel").value = currentSettings.mmSingleClick || "toggleMute";
  document.getElementById("mmDoubleClickSel").value = currentSettings.mmDoubleClick || (currentSettings.enableDoubleClickEdit === false ? "none" : "toggleEdit");
  document.getElementById("mmTripleClickSel").value = currentSettings.mmTripleClick || "none";
  document.getElementById("mmScrollActionSel").value = currentSettings.mmScrollAction || "navigate";
  document.getElementById("mmEmptyFolderSel").value = currentSettings.emptyFolderAction || "none";
  document.getElementById("mmSourceFallbackSel").value = currentSettings.sourceFallbackAction || "none";

  document.getElementById("navSingleClickSel").value = currentSettings.navSingleClick || "enterExit";
  document.getElementById("navDoubleClickSel").value = currentSettings.navDoubleClick || "openVolumeOverlay";
  document.getElementById("navTripleClickSel").value = currentSettings.navTripleClick || "none";
  document.getElementById("navScrollActionSel").value = currentSettings.navScrollAction || "navigate";
  document.getElementById("navEmptyFolderSel").value = currentSettings.emptyFolderAction || "none";
  showEl("navEmptyFolderField", (currentSettings.navMode || "tree") === "tree");
  const nt = currentSettings.navVolTimeout || 0;
  document.getElementById("navTimeoutRange").value = nt;
  document.getElementById("navTimeoutVal").innerText = nt > 0 ? `${nt}s` : "Off";
  document.getElementById("navVolStepRange").value = currentSettings.volumeStep || 2;
  document.getElementById("navVolStepVal").innerText = (currentSettings.volumeStep || 2) + "%";
  updateSegmented("segCompanionKey", currentSettings.companionKeyBehavior || "toggleMute");
  updateSegmented("segCaptureMode", currentSettings.captureMode || "focusToggle");
  updateCaptureModeHint(currentSettings.captureMode || "focusToggle");

  normalizeClickTargets();
  renderSpecificTargetsTree();
  updateItemsHeaderTitle();
}

function populateDropdowns() {
  const gSel = document.getElementById("singleGroupSelect");
  const sSel = document.getElementById("singleSourceSelect");
  gSel.innerHTML = "";
  sSel.innerHTML = "";

  cachedGroups.forEach(g => {
    const o1 = document.createElement("option");
    o1.value = g.id;
    o1.innerText = g.name;
    if (g.id === currentSettings.groupId) o1.selected = true;
    gSel.appendChild(o1);

    (g.sources || []).forEach(s => {
      const o3 = document.createElement("option");
      o3.value = s.id;
      o3.innerText = `${s.name} (${g.name})`;
      if (s.id === currentSettings.sourceId) o3.selected = true;
      sSel.appendChild(o3);
    });
  });

  renderSpecificTargetsTree();
}

function renderSpecificTargetsTree() {
  const box = document.getElementById("specificTargetsTree");
  const countEl = document.getElementById("specificTargetCount");
  if (!box) return;
  normalizeClickTargets();
  const targets = currentSettings.clickTargets || [];
  if (countEl) countEl.innerText = `${targets.length} selected`;

  box.innerHTML = "";
  const isSel = (type, id) => targets.some(t => t.type === type && t.id === id);

  cachedGroups.forEach(g => {
    const gWrap = document.createElement("div");
    gWrap.className = "tree-group";

    const gRow = document.createElement("div");
    gRow.className = "tree-row group-row";
    gRow.style.gridTemplateColumns = "18px 1fr";
    const gChk = document.createElement("input");
    gChk.type = "checkbox";
    gChk.id = `fe_ct_g_${g.id}`;
    gChk.checked = isSel("group", g.id);
    gChk.addEventListener("change", () => toggleClickTarget("group", g.id, g.name, gChk.checked));
    const gLbl = document.createElement("label");
    gLbl.htmlFor = gChk.id;
    gLbl.innerText = `📁 ${g.name}`;
    gRow.append(gChk, gLbl);
    gWrap.appendChild(gRow);

    (g.sources || []).forEach(s => {
      const sRow = document.createElement("div");
      sRow.className = "tree-row source-row";
      sRow.style.gridTemplateColumns = "18px 1fr";
      const sChk = document.createElement("input");
      sChk.type = "checkbox";
      sChk.id = `fe_ct_s_${s.id}`;
      sChk.checked = isSel("source", s.id);
      sChk.addEventListener("change", () => toggleClickTarget("source", s.id, s.name, sChk.checked));
      const sLbl = document.createElement("label");
      sLbl.htmlFor = sChk.id;
      sLbl.innerText = s.name;
      sRow.append(sChk, sLbl);
      gWrap.appendChild(sRow);
    });

    box.appendChild(gWrap);
  });
}

function toggleClickTarget(type, id, name, checked) {
  normalizeClickTargets();
  let arr = [...(currentSettings.clickTargets || [])];
  if (checked) {
    if (!arr.some(x => x.type === type && x.id === id)) arr.push({ type, id, name });
  } else {
    arr = arr.filter(x => !(x.type === type && x.id === id));
  }
  currentSettings.clickTargets = arr;
  const countEl = document.getElementById("specificTargetCount");
  if (countEl) countEl.innerText = `${arr.length} selected`;
  scheduleSave();
}

function buildTreeFp(groups) {
  return (currentSettings.navMode || "tree") + "::" + searchQuery + "::" +
    groups.map(g => `${g.id}:${g.name}:[${(g.sources || []).map(s => `${s.id}:${s.name}`).join(",")}]`).join("|");
}

function getSelectedSets() {
  if (isMultiMeter()) {
    const grp = new Set();
    const src = new Set();
    (currentSettings.selectedItems || []).forEach(it => {
      if (it.type === "group") grp.add(it.id);
      else src.add(it.id);
    });
    return { grp, src };
  }
  return {
    grp: new Set(currentSettings.selectedGroups || []),
    src: new Set(currentSettings.selectedSources || [])
  };
}

function renderTree(force) {
  const container = document.getElementById("treeContainer");
  const fp = buildTreeFp(cachedGroups);
  if (!force && fp === lastTreeFp) return;
  lastTreeFp = fp;
  container.innerHTML = "";

  const q = searchQuery.trim().toLowerCase();
  const { grp, src } = getSelectedSets();
  const mode = currentAction === ACTION_NAVIGATOR ? (currentSettings.navMode || "tree") : "tree";

  cachedGroups.forEach(g => {
    const matchedSources = (g.sources || []).filter(s => !q || s.name.toLowerCase().includes(q) || g.name.toLowerCase().includes(q));
    const groupMatches = !q || g.name.toLowerCase().includes(q) || matchedSources.length > 0;
    if (!groupMatches) return;

    const gWrap = document.createElement("div");
    gWrap.className = "tree-group";

    if (mode !== "sources") {
      gWrap.appendChild(createTreeRow("group", g, g.name, grp.has(g.id)));
    } else {
      const hdr = document.createElement("div");
      hdr.style.cssText = "font-size:11px;font-weight:700;color:var(--accent);padding:4px 8px;";
      hdr.innerText = `📁 ${g.name}`;
      gWrap.appendChild(hdr);
    }

    if (mode !== "groups") {
      matchedSources.forEach(s => {
        gWrap.appendChild(createTreeRow("source", s, s.name, src.has(s.id)));
      });
    }

    container.appendChild(gWrap);
  });

  updateLiveMeters();
}

function createTreeRow(type, item, labelText, checked) {
  const row = document.createElement("div");
  row.className = "tree-row " + (type === "group" ? "group-row" : "source-row");

  const chk = document.createElement("input");
  chk.type = "checkbox";
  chk.id = `tree_${type}_${item.id}`;
  chk.checked = checked;
  const atCap = currentAction === ACTION_MULTIMETER_KEY && (currentSettings.selectedItems || []).length >= MAX_KEY_METER_ITEMS;
  chk.disabled = atCap && !checked;
  chk.addEventListener("change", () => toggleItem(type, item.id, item.name, chk.checked));

  const lbl = document.createElement("label");
  lbl.htmlFor = chk.id;
  lbl.innerText = type === "group" ? `📁 ${labelText}` : labelText;

  const vu = document.createElement("div");
  vu.className = "vu";
  const fill = document.createElement("div");
  fill.className = "vu-fill";
  fill.setAttribute("data-vu", `${type}|${item.id}`);
  vu.appendChild(fill);

  const pct = document.createElement("div");
  pct.className = "pct";
  pct.setAttribute("data-pct", `${type}|${item.id}`);
  pct.innerText = `${item.volumePercent ?? 100}%`;

  const m = document.createElement("div");
  m.setAttribute("data-mute", `${type}|${item.id}`);
  if (item.isMuted) {
    m.className = "mute-dot";
    m.innerText = "M";
  }

  row.append(chk, lbl, vu, pct, m);
  return row;
}

function updateLiveMeters() {
  const map = new Map();
  cachedGroups.forEach(g => {
    map.set(`group|${g.id}`, g);
    (g.sources || []).forEach(s => map.set(`source|${s.id}`, s));
  });

  document.querySelectorAll("[data-vu]").forEach(el => {
    const it = map.get(el.getAttribute("data-vu"));
    if (!it) return;
    const widthPct = it.isMuted ? 0 : Math.round(Math.max(0, Math.min(1, it.peakMeter || 0)) * 100);
    el.style.width = `${widthPct}%`;
  });

  document.querySelectorAll("[data-pct]").forEach(el => {
    const it = map.get(el.getAttribute("data-pct"));
    if (it) el.innerText = `${it.volumePercent ?? 100}%`;
  });

  document.querySelectorAll("[data-mute]").forEach(el => {
    const it = map.get(el.getAttribute("data-mute"));
    if (!it) return;
    if (it.isMuted) {
      el.className = "mute-dot";
      el.innerText = "M";
    } else {
      el.className = "";
      el.innerText = "";
    }
  });
}

function toggleItem(type, id, name, checked) {
  if (isMultiMeter()) {
    let items = Array.isArray(currentSettings.selectedItems) ? [...currentSettings.selectedItems] : [];
    if (checked) {
      if (currentAction === ACTION_MULTIMETER_KEY && items.length >= MAX_KEY_METER_ITEMS) {
        renderTree(true);
        return;
      }
      if (!items.some(x => x.type === type && x.id === id)) items.push({ type, id, name });
    } else {
      items = items.filter(x => !(x.type === type && x.id === id));
    }
    currentSettings.selectedItems = items;
  }

  const key = type === "group" ? "selectedGroups" : "selectedSources";
  let list = Array.isArray(currentSettings[key]) ? [...currentSettings[key]] : [];
  if (checked) {
    if (!list.includes(id)) list.push(id);
  } else {
    list = list.filter(x => x !== id);
  }
  currentSettings[key] = list;
  currentSettings.hasInitializedFilter = true;
  renderOrderList();
  renderTree(true);
  updateItemsHeaderTitle();
  scheduleSave();
}

function renderOrderList() {
  if (!isMultiMeter()) return;
  const listEl = document.getElementById("orderList");
  const items = Array.isArray(currentSettings.selectedItems) ? currentSettings.selectedItems : [];
  const fp = items.map(x => `${x.type}:${x.id}`).join("|");
  if (fp === lastOrderFp && listEl.children.length > 0) return;
  lastOrderFp = fp;
  listEl.innerHTML = "";

  if (items.length === 0) {
    listEl.innerHTML = '<div class="field-hint" style="padding:8px;text-align:center;border:1px dashed var(--border);border-radius:8px;">Check items below to display them as bars.</div>';
    return;
  }

  items.forEach((it, idx) => {
    const row = document.createElement("div");
    row.className = "order-item";
    row.draggable = true;
    row.addEventListener("dragstart", () => { dragIndex = idx; row.classList.add("dragging"); });
    row.addEventListener("dragend", () => { dragIndex = -1; row.classList.remove("dragging"); });
    row.addEventListener("dragover", e => e.preventDefault());
    row.addEventListener("drop", () => {
      if (dragIndex < 0 || dragIndex === idx) return;
      const arr = [...currentSettings.selectedItems];
      const [moved] = arr.splice(dragIndex, 1);
      arr.splice(idx, 0, moved);
      currentSettings.selectedItems = arr;
      renderOrderList();
      scheduleSave();
    });

    const num = document.createElement("span");
    num.className = "idx";
    num.innerText = idx + 1;

    const tag = document.createElement("span");
    tag.className = "tag" + (it.type === "source" ? " src" : "");
    tag.innerText = it.type === "group" ? "GRP" : "SRC";

    const name = document.createElement("span");
    name.className = "name";
    name.innerText = it.name || it.id;

    const acts = document.createElement("div");
    acts.className = "order-actions";
    const up = document.createElement("button");
    up.className = "btn btn-xs";
    up.innerText = "↑";
    up.disabled = idx === 0;
    up.addEventListener("click", () => moveItem(idx, -1));

    const dn = document.createElement("button");
    dn.className = "btn btn-xs";
    dn.innerText = "↓";
    dn.disabled = idx === items.length - 1;
    dn.addEventListener("click", () => moveItem(idx, 1));

    const rm = document.createElement("button");
    rm.className = "btn btn-xs";
    rm.innerText = "✕";
    rm.addEventListener("click", () => {
      toggleItem(it.type, it.id, it.name, false);
      renderTree(true);
    });

    acts.append(up, dn, rm);
    row.append(num, tag, name, acts);
    listEl.appendChild(row);
  });
}

function moveItem(idx, delta) {
  const arr = [...(currentSettings.selectedItems || [])];
  const target = idx + delta;
  if (target < 0 || target >= arr.length) return;
  [arr[idx], arr[target]] = [arr[target], arr[idx]];
  currentSettings.selectedItems = arr;
  renderOrderList();
  scheduleSave();
}

function scheduleSave() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(saveNow, 60);
}

async function saveNow() {
  try {
    const res = await fetch(apiUrl("/api/save"), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(currentSettings)
    });
    if (!res.ok) return;
    const data = await res.json();
    if (data.previewDataUri) updatePreviewFromUri(data.previewDataUri);
    const pill = document.getElementById("savedPill");
    pill.classList.add("show");
    clearTimeout(pill._t);
    pill._t = setTimeout(() => pill.classList.remove("show"), 1100);
  } catch (e) { }
}

async function simulate(command) {
  try {
    const res = await fetch(apiUrl("/api/simulate"), {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ command })
    });
    if (!res.ok) return;
    const data = await res.json();
    if (data.previewDataUri) updatePreviewFromUri(data.previewDataUri);
  } catch (e) { }
}

// Wire controls
function updateCaptureModeHint(mode) {
  const el = document.getElementById("captureModeHint");
  if (!el) return;
  if (mode === "latchToggle") {
    el.innerHTML = "<strong>Single-Slot Latch:</strong> Press once to capture the focused window. Press again <em>anywhere</em> — even after closing the app — to remove it.";
  } else {
    el.innerHTML = "<strong>Per-Window Toggle:</strong> Press while focused on a game/app to add its audio to the target group. Press again while focused on that same window to remove it.";
  }
}

bindSegmented("segNavMode", "navMode", (m) => {
  showEl("navEmptyFolderField", m === "tree");
  renderTree(true);
});
bindSegmented("segCompanionKey", "companionKeyBehavior");
bindSegmented("segCaptureMode", "captureMode", (m) => updateCaptureModeHint(m));
bindSegmented("segOrientation", "orientation");
bindSegmented("segLayoutMode", "layoutMode", () => updateItemsHeaderTitle());
bindSegmented("segTextAlign", "textAlign");
bindSegmented("segTruncate", "labelTruncateMode");
bindSegmented("segKeyClick", "keyClickBehavior", v => showEl("specificTargetField", v === "muteSpecific"));

document.getElementById("chkVolumeTick").addEventListener("change", e => { currentSettings.showVolumeTick = e.target.checked; scheduleSave(); });
document.getElementById("chkShowVolPct").addEventListener("change", e => {
  currentSettings.showVolumePercent = e.target.checked;
  showEl("volPctOptionsWrap", e.target.checked);
  scheduleSave();
});
bindSegmented("segVolPctPos", "volumePercentPosition");
document.getElementById("volFontScaleRange").addEventListener("input", e => {
  currentSettings.volumePercentFontScale = parseInt(e.target.value, 10);
  document.getElementById("volFontScaleVal").innerText = e.target.value + "%";
  scheduleSave();
});
document.getElementById("fontScaleRange").addEventListener("input", e => {
  currentSettings.labelFontScale = parseInt(e.target.value, 10);
  document.getElementById("fontScaleVal").innerText = e.target.value + "%";
  scheduleSave();
});
document.getElementById("mmSingleClickSel").addEventListener("change", e => { currentSettings.mmSingleClick = e.target.value; scheduleSave(); });
document.getElementById("mmDoubleClickSel").addEventListener("change", e => {
  currentSettings.mmDoubleClick = e.target.value;
  currentSettings.enableDoubleClickEdit = e.target.value === "toggleEdit";
  scheduleSave();
});
document.getElementById("mmTripleClickSel").addEventListener("change", e => { currentSettings.mmTripleClick = e.target.value; scheduleSave(); });
document.getElementById("mmScrollActionSel").addEventListener("change", e => { currentSettings.mmScrollAction = e.target.value; scheduleSave(); });
document.getElementById("navEmptyFolderSel").addEventListener("change", e => { currentSettings.emptyFolderAction = e.target.value; document.getElementById("mmEmptyFolderSel").value = e.target.value; scheduleSave(); });
document.getElementById("mmEmptyFolderSel").addEventListener("change", e => { currentSettings.emptyFolderAction = e.target.value; document.getElementById("navEmptyFolderSel").value = e.target.value; scheduleSave(); });
document.getElementById("mmSourceFallbackSel").addEventListener("change", e => { currentSettings.sourceFallbackAction = e.target.value; scheduleSave(); });
document.getElementById("customTitleInput").addEventListener("input", e => { currentSettings.customTitle = e.target.value; scheduleSave(); });
document.getElementById("timeoutRange").addEventListener("input", e => {
  currentSettings.editTimeout = parseInt(e.target.value, 10);
  document.getElementById("timeoutVal").innerText = e.target.value + "s";
  scheduleSave();
});
document.getElementById("volStepRange").addEventListener("input", e => {
  currentSettings.volumeStep = parseInt(e.target.value, 10);
  document.getElementById("volStepVal").innerText = e.target.value + "%";
  document.getElementById("navVolStepRange").value = e.target.value;
  document.getElementById("navVolStepVal").innerText = e.target.value + "%";
  scheduleSave();
});
document.getElementById("navSingleClickSel").addEventListener("change", e => { currentSettings.navSingleClick = e.target.value; scheduleSave(); });
document.getElementById("navDoubleClickSel").addEventListener("change", e => { currentSettings.navDoubleClick = e.target.value; scheduleSave(); });
document.getElementById("navTripleClickSel").addEventListener("change", e => { currentSettings.navTripleClick = e.target.value; scheduleSave(); });
document.getElementById("navScrollActionSel").addEventListener("change", e => { currentSettings.navScrollAction = e.target.value; scheduleSave(); });
document.getElementById("navTimeoutRange").addEventListener("input", e => {
  const v = parseInt(e.target.value, 10);
  currentSettings.navVolTimeout = v;
  document.getElementById("navTimeoutVal").innerText = v > 0 ? `${v}s` : "Off";
  scheduleSave();
});
document.getElementById("navVolStepRange").addEventListener("input", e => {
  currentSettings.volumeStep = parseInt(e.target.value, 10);
  document.getElementById("navVolStepVal").innerText = e.target.value + "%";
  document.getElementById("volStepRange").value = e.target.value;
  document.getElementById("volStepVal").innerText = e.target.value + "%";
  scheduleSave();
});
document.getElementById("singleGroupSelect").addEventListener("change", e => {
  currentSettings.groupId = e.target.value;
  currentSettings.groupName = e.target.options[e.target.selectedIndex]?.text || "";
  scheduleSave();
});
document.getElementById("singleSourceSelect").addEventListener("change", e => {
  currentSettings.sourceId = e.target.value;
  currentSettings.sourceName = e.target.options[e.target.selectedIndex]?.text || "";
  scheduleSave();
});
document.getElementById("searchInput").addEventListener("input", e => {
  searchQuery = e.target.value;
  renderTree(true);
});

document.getElementById("btnSelectGroups").addEventListener("click", () => {
  const base = cachedGroups.map(g => ({ type: "group", id: g.id, name: g.name }));
  const capped = currentAction === ACTION_MULTIMETER_KEY ? base.slice(0, MAX_KEY_METER_ITEMS) : base;
  currentSettings.selectedGroups = capped.map(x => x.id);
  currentSettings.selectedSources = [];
  if (isMultiMeter()) currentSettings.selectedItems = capped;
  currentSettings.hasInitializedFilter = true;
  renderOrderList();
  renderTree(true);
  updateItemsHeaderTitle();
  scheduleSave();
});

document.getElementById("btnSelectSources").addEventListener("click", () => {
  const allS = cachedGroups.flatMap(g => (g.sources || []).map(s => ({ type: "source", id: s.id, name: s.name })));
  const capped = currentAction === ACTION_MULTIMETER_KEY ? allS.slice(0, MAX_KEY_METER_ITEMS) : allS;
  currentSettings.selectedGroups = [];
  currentSettings.selectedSources = capped.map(x => x.id);
  if (isMultiMeter()) currentSettings.selectedItems = capped;
  currentSettings.hasInitializedFilter = true;
  renderOrderList();
  renderTree(true);
  updateItemsHeaderTitle();
  scheduleSave();
});

document.getElementById("btnClearAll").addEventListener("click", () => {
  currentSettings.selectedGroups = [];
  currentSettings.selectedSources = [];
  currentSettings.selectedItems = [];
  currentSettings.hasInitializedFilter = true;
  renderOrderList();
  renderTree(true);
  updateItemsHeaderTitle();
  scheduleSave();
});

document.querySelectorAll("[data-zoom]").forEach(btn => {
  btn.addEventListener("click", () => {
    previewZoom = parseInt(btn.getAttribute("data-zoom"), 10);
    document.querySelectorAll("[data-zoom]").forEach(b => b.classList.toggle("active", b === btn));
    refreshPreviewPng();
  });
});

document.getElementById("simPrevBtn").addEventListener("click", () => simulate("scrollUp"));
document.getElementById("simNextBtn").addEventListener("click", () => simulate("scrollDown"));
document.getElementById("simClickBtn").addEventListener("click", () => simulate("click"));
document.getElementById("simDblBtn").addEventListener("click", () => simulate("doubleClick"));
document.getElementById("simTplBtn").addEventListener("click", () => simulate("tripleClick"));

// Initialize and keep live meters, preview, and action switcher fresh
loadInstances();
loadState(true);
setInterval(() => {
  if (document.hidden) return;
  loadState(false);
  refreshPreviewPng();
}, 140);
setInterval(() => {
  if (document.hidden) return;
  loadInstances();
}, 2000);
setInterval(() => {
  fetch(apiUrl("/api/heartbeat"), { method: "POST" }).catch(() => {});
}, 15000);
