let websocket = null;
let currentContext = null;
let currentAction = "";
let currentSettings = {
  groupId: "",
  groupName: "",
  sourceId: "",
  sourceName: "",
  volumeStep: 2,
  navMode: "tree",
  selectorMode: "sources",
  editTimeout: 5,
  hasInitializedFilter: false,
  selectedGroups: [],
  selectedSources: [],
  selectedItems: [],
  customTitle: "",
  orientation: "horizontal",
  layoutMode: "auto",
  textAlign: "left",
  labelTruncateMode: "threeDot",
  labelFontScale: 100,
  showVolumePercent: false,
  volumePercentPosition: "opposite",
  volumePercentFontScale: 100,
  showVolumeTick: true,
  keyClickBehavior: "muteSelected",
  clickTargets: [],
  enableDoubleClickEdit: true,
  navSingleClick: "enterExit",
  navDoubleClick: "openVolumeOverlay",
  navTripleClick: "none",
  navScrollAction: "navigate",
  navVolTimeout: 0,
  companionKeyBehavior: "toggleMute",
  mmSingleClick: "toggleMute",
  mmDoubleClick: "toggleEdit",
  mmTripleClick: "none",
  mmScrollAction: "navigate",
  emptyFolderAction: "none",
  sourceFallbackAction: "none",
  captureMode: "focusToggle"
};

const MAX_KEY_METER_ITEMS = 6;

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

let cachedGroups = [];
let currentController = "Keypad";
let settingsLoaded = false;
let sourcesLoaded = false;
let lastStructureFp = "";
let activeTab = "";
let tabConfig = [];
let editorUrl = "";
let editorOpenApiUrl = "";
let editorSaveApiUrl = "";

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

function getKeyCap() {
  return currentAction === ACTION_MULTIMETER_KEY ? MAX_KEY_METER_ITEMS : 999;
}

function updateChecklistTitleCount() {
  const chkTitle = document.getElementById("checklistTitle");
  if (!chkTitle) return;
  if (currentAction === ACTION_MULTIMETER_KEY) {
    const cnt = Array.isArray(currentSettings.selectedItems) ? currentSettings.selectedItems.length : 0;
    chkTitle.innerText = `Displayed Bars (${cnt}/${MAX_KEY_METER_ITEMS})`;
  }
}

function isMultiMeterAction() {
  return currentAction === ACTION_MULTIMETER_KEY || currentAction === ACTION_MULTIMETER_KNOB;
}

function connectElgatoStreamDeckSocket(inPort, inPropertyInspectorUUID, inRegisterEvent, inInfo, inActionInfo) {
  try {
    const actionInfo = JSON.parse(inActionInfo);
    currentContext = actionInfo.context;
    currentAction = actionInfo.action || "";
    currentController = (actionInfo.payload && actionInfo.payload.controller) || "Keypad";
    if (actionInfo.payload && actionInfo.payload.settings) {
      Object.assign(currentSettings, actionInfo.payload.settings);
      settingsLoaded = true;
    }
  } catch (e) { }

  initUi();

  websocket = new WebSocket("ws://127.0.0.1:" + inPort);

  websocket.onopen = function () {
    websocket.send(JSON.stringify({ event: inRegisterEvent, uuid: inPropertyInspectorUUID }));
    if (currentContext) {
      websocket.send(JSON.stringify({ event: "getSettings", context: currentContext }));
    }

    // Fallback in case host does not send didReceiveSettings promptly
    setTimeout(() => {
      if (!settingsLoaded) {
        settingsLoaded = true;
        if (cachedGroups.length > 0) {
          ensureFilterInitialized(cachedGroups);
          populateChecklist(cachedGroups, true);
        }
      }
    }, 900);

    requestSourcesFromPlugin();

    const pollTimer = setInterval(() => {
      if (!sourcesLoaded && websocket && websocket.readyState === WebSocket.OPEN) {
        requestSourcesFromPlugin();
      } else if (sourcesLoaded) {
        clearInterval(pollTimer);
      }
    }, 1000);
  };

  websocket.onmessage = function (evt) {
    try {
      const data = JSON.parse(evt.data);
      const payload = data.payload || data;

      if (data.event === "didReceiveSettings" && payload && payload.settings) {
        Object.assign(currentSettings, payload.settings);
        settingsLoaded = true;
        syncUiFromSettings();
        if (cachedGroups.length > 0) {
          ensureFilterInitialized(cachedGroups);
          populateChecklist(cachedGroups, false);
          populateSpecificTargetDropdown(cachedGroups);
        }
      }

      // Feedback when browser Full Editor is launched
      if (data.event === "sendToPropertyInspector" && payload && payload.editorOpened) {
        const btn = document.getElementById("openFullEditorBtn");
        if (btn) {
          btn.innerText = payload.launched ? "✓ Opened" : "↗ Retry";
          if (!payload.launched && payload.editorUrl && websocket && websocket.readyState === WebSocket.OPEN) {
            websocket.send(JSON.stringify({ event: "openUrl", payload: { url: payload.editorUrl } }));
          }
          clearTimeout(btn._t);
          btn._t = setTimeout(() => { btn.innerText = "↗ Full Editor"; }, 1800);
        }
      }

      // Sync live updates pushed from the browser Full Editor
      if (data.event === "sendToPropertyInspector" && payload && payload.settings) {
        Object.assign(currentSettings, payload.settings);
        settingsLoaded = true;
        syncUiFromSettings();
        if (cachedGroups.length > 0) {
          populateChecklist(cachedGroups, false);
          populateSpecificTargetDropdown(cachedGroups);
        }
      }

      if (payload && payload.editorUrl) {
        editorUrl = payload.editorUrl;
        editorOpenApiUrl = payload.editorOpenApiUrl || "";
        editorSaveApiUrl = payload.editorSaveApiUrl || "";
      }

      if (payload && payload.groups) {
        cachedGroups = payload.groups;
        sourcesLoaded = true;
        setConnectedState(true);
        if (settingsLoaded) {
          ensureFilterInitialized(cachedGroups);
        }
        populateDropdowns(cachedGroups);
        populateSpecificTargetDropdown(cachedGroups);
        populateChecklist(cachedGroups, false);
      }
    } catch (e) { }
  };
}

function show(id, visible) {
  const el = document.getElementById(id);
  if (!el) return;
  if (visible) el.classList.remove("hidden");
  else el.classList.add("hidden");
}

function setupTabs(defs) {
  tabConfig = defs;
  const bar = document.getElementById("piTabs");
  if (!bar) return;
  bar.innerHTML = "";
  if (!defs || defs.length === 0) {
    bar.style.display = "none";
    return;
  }
  bar.style.display = "flex";
  activeTab = defs[0].id;
  defs.forEach(t => {
    const btn = document.createElement("div");
    btn.className = "tab-btn" + (t.id === activeTab ? " active" : "");
    btn.innerText = t.label;
    btn.addEventListener("click", () => switchTab(t.id));
    bar.appendChild(btn);
  });
  applyTabVisibility();
}

function switchTab(id) {
  activeTab = id;
  document.querySelectorAll("#piTabs .tab-btn").forEach((b, i) => {
    b.classList.toggle("active", tabConfig[i] && tabConfig[i].id === id);
  });
  applyTabVisibility();
}

function applyTabVisibility() {
  const allManaged = new Set();
  tabConfig.forEach(t => t.sections.forEach(s => allManaged.add(s)));
  allManaged.forEach(id => show(id, false));
  const cur = tabConfig.find(t => t.id === activeTab);
  if (cur) cur.sections.forEach(id => show(id, true));
}

function initUi() {
  const title = document.getElementById("actionTitle");
  const icon = document.getElementById("actionIcon");
  const linkNote = document.getElementById("linkInfoNote");
  const openEditorBtn = document.getElementById("openFullEditorBtn");

  if (openEditorBtn) {
    openEditorBtn.addEventListener("click", async (e) => {
      e.preventDefault();
      e.stopPropagation();
      openEditorBtn.blur();
      openEditorBtn.innerText = "Opening...";

      // Primary path: direct tokenized loopback POST to WeWillVbanPlugin (works even when StreamDock drops sendToPlugin!)
      if (editorOpenApiUrl) {
        try {
          const res = await fetch(editorOpenApiUrl, { method: "POST" });
          if (res.ok) {
            const data = await res.json();
            if (data && data.launched) {
              openEditorBtn.innerText = "✓ Opened";
              setTimeout(() => { openEditorBtn.innerText = "↗ Full Editor"; }, 1600);
              return;
            }
          }
        } catch (err) { }
      }

      // Fallback 1: SDK openUrl event (if editorUrl was provided by plugin)
      if (editorUrl) {
        if (websocket && websocket.readyState === WebSocket.OPEN) {
          websocket.send(JSON.stringify({ event: "openUrl", payload: { url: editorUrl } }));
        }
        try { window.open(editorUrl, "_blank"); } catch (err) { }
        openEditorBtn.innerText = "✓ Opened";
        setTimeout(() => { openEditorBtn.innerText = "↗ Full Editor"; }, 1600);
        return;
      }

      // Fallback 2: standard SDK sendToPlugin (Elgato Stream Deck)
      if (websocket && websocket.readyState === WebSocket.OPEN) {
        websocket.send(JSON.stringify({
          event: "sendToPlugin",
          action: currentAction,
          context: currentContext,
          payload: { request: "openFullEditor" }
        }));
      }
      setTimeout(() => {
        if (openEditorBtn.innerText === "Opening...") {
          openEditorBtn.innerText = "No URL";
          setTimeout(() => { openEditorBtn.innerText = "↗ Full Editor"; }, 1800);
        }
      }, 1800);
    });
  }

  const chkTip = document.getElementById("checklistTip");
  const chkTitle = document.getElementById("checklistTitle");

  if (currentAction === ACTION_GROUP) {
    title.innerText = "Mixer Group";
    icon.innerText = "📁";
    show("groupSection", true);
    show("volStepSection", true);
  } else if (currentAction === ACTION_SOURCE) {
    title.innerText = "Audio Source";
    icon.innerText = "🔊";
    show("sourceSection", true);
    show("volStepSection", true);
  } else if (currentAction === ACTION_NAVIGATOR) {
    title.innerText = "Navigator (1: Browser)";
    icon.innerText = "🧭";
    if (linkNote) {
      linkNote.style.display = "block";
      linkNote.innerHTML = "↔ Syncs with <strong>Companion (2: Volume &amp; Mute)</strong> keys &amp; knobs when placed together — or works standalone with gestures.";
    }
    setupTabs([
      { id: "mode", label: "Mode", sections: ["navigatorSection"] },
      { id: "gestures", label: "Gestures", sections: ["navGesturesSection"] },
      { id: "items", label: "Items", sections: ["checklistSection"] }
    ]);
    if (chkTitle) chkTitle.innerText = "Visible Items";
    if (chkTip) chkTip.innerText = "Unchecked items are skipped in rotation.";
  } else if (currentAction === ACTION_COMPANION) {
    title.innerText = "Companion (2: Vol/Mute)";
    icon.innerText = "🎛";
    if (linkNote) {
      linkNote.style.display = "block";
      linkNote.innerHTML = "↔ Syncs live with <strong>Navigator (1: Browser)</strong> to display, mute, or toggle Edit Mode on the focused item.";
    }
    show("companionSection", true);
    show("companionKeyRow", currentController === "Keypad");
    show("volStepSection", currentController !== "Keypad");
  } else if (currentAction === ACTION_SELECTOR) {
    title.innerText = "Smart Selector";
    icon.innerText = "🎚";
    setupTabs([
      { id: "opts", label: "Options", sections: ["selectorSection", "volStepSection"] },
      { id: "items", label: "Items", sections: ["checklistSection"] }
    ]);
  } else if (currentAction === ACTION_MUTETOGGLE) {
    title.innerText = "Mute Toggle";
    icon.innerText = "🔇";
    if (chkTitle) chkTitle.innerText = "Target Items";
    if (chkTip) chkTip.innerText = "Checked items mute/unmute together.";
    setupTabs([
      { id: "items", label: "Items", sections: ["checklistSection"] },
      { id: "opts", label: "Title", sections: ["muteToggleSection"] }
    ]);
  } else if (currentAction === ACTION_MASTER) {
    title.innerText = "Master Mute All";
    icon.innerText = "🔇";
    show("companionSection", false);
  } else if (currentAction === ACTION_MULTIMETER_KEY) {
    title.innerText = "Multi Meter (Key)";
    icon.innerText = "📊";
    if (chkTitle) chkTitle.innerText = "Displayed Bars";
    if (chkTip) chkTip.innerText = "Use ↗ Full Editor to reorder bars & preview live.";
    setupTabs([
      { id: "items", label: "Items", sections: ["checklistSection"] },
      { id: "layout", label: "Layout", sections: ["mmLayoutSection"] },
      { id: "action", label: "Click", sections: ["mmKeyActionSection"] }
    ]);
  } else if (currentAction === ACTION_MULTIMETER_KNOB) {
    title.innerText = "Multi Meter (Knob)";
    icon.innerText = "📈";
    if (chkTitle) chkTitle.innerText = "Displayed Bars";
    if (chkTip) chkTip.innerText = "Rotate to scroll arrow. Use ↗ Full Editor to reorder.";
    setupTabs([
      { id: "items", label: "Items", sections: ["checklistSection"] },
      { id: "layout", label: "Layout", sections: ["mmLayoutSection"] },
      { id: "action", label: "Knob", sections: ["mmKnobActionSection", "volStepSection"] }
    ]);
  } else if (currentAction === ACTION_CAPTURE_ACTIVE) {
    title.innerText = "Capture Active App";
    icon.innerText = "🎯";
    show("groupSection", true);
    show("captureActiveSection", true);
  }

  bindInputHandlers();
  syncUiFromSettings();
}

function bindSegmented(segId, settingKey, onChanged) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.querySelectorAll("button").forEach(btn => {
    btn.addEventListener("click", () => {
      currentSettings[settingKey] = btn.getAttribute("data-val");
      updateSegmentedUi(segId, currentSettings[settingKey]);
      if (onChanged) onChanged(currentSettings[settingKey]);
      saveSettings();
    });
  });
}

function updateSegmentedUi(segId, val) {
  const seg = document.getElementById(segId);
  if (!seg) return;
  seg.querySelectorAll("button").forEach(btn => {
    btn.classList.toggle("active", btn.getAttribute("data-val") === String(val));
  });
}

function bindInputHandlers() {
  bindSegmented("segOrientation", "orientation");
  bindSegmented("segCompanionKeyPi", "companionKeyBehavior");
  bindSegmented("segCaptureModePi", "captureMode", (m) => {
    const tip = document.getElementById("captureModeTipPi");
    if (tip) tip.innerText = m === "latchToggle"
      ? "Press once to capture; press again anywhere (even if closed) to remove."
      : "Focus a window & press to add/remove it from the group above.";
  });
  bindSegmented("segLayoutMode", "layoutMode");
  bindSegmented("segTextAlign", "textAlign");
  bindSegmented("segTruncate", "labelTruncateMode");
  bindSegmented("segKeyClick", "keyClickBehavior", (v) => {
    show("specificTargetRow", v === "muteSpecific");
  });

  const chkVol = document.getElementById("chkShowVolPct");
  if (chkVol) chkVol.addEventListener("change", () => {
    currentSettings.showVolumePercent = chkVol.checked;
    show("piVolPctRow", chkVol.checked);
    saveSettings();
  });

  const volPosSel = document.getElementById("piVolPctPos");
  if (volPosSel) volPosSel.addEventListener("change", (e) => {
    currentSettings.volumePercentPosition = e.target.value;
    saveSettings();
  });

  const vfscEl = document.getElementById("piVolFontScale");
  const vfscVal = document.getElementById("piVolFontScaleVal");
  if (vfscEl && vfscVal) vfscEl.addEventListener("input", () => {
    vfscVal.innerText = vfscEl.value + "%";
    currentSettings.volumePercentFontScale = parseInt(vfscEl.value, 10);
    saveSettings();
  });

  const chkTick = document.getElementById("chkVolumeTick");
  if (chkTick) chkTick.addEventListener("change", () => { currentSettings.showVolumeTick = chkTick.checked; saveSettings(); });

  const fscEl = document.getElementById("piFontScale");
  const fscVal = document.getElementById("piFontScaleVal");
  if (fscEl && fscVal) fscEl.addEventListener("input", () => {
    fscVal.innerText = fscEl.value + "%";
    currentSettings.labelFontScale = parseInt(fscEl.value, 10);
    saveSettings();
  });

  const chkDbl = document.getElementById("chkDoubleClickEdit");
  if (chkDbl) chkDbl.addEventListener("change", () => {
    currentSettings.enableDoubleClickEdit = chkDbl.checked;
    show("mmTimeoutRow", chkDbl.checked);
    saveSettings();
  });

  const customTitleInput = document.getElementById("customTitleInput");
  if (customTitleInput) customTitleInput.addEventListener("input", (e) => {
    currentSettings.customTitle = e.target.value;
    saveSettings();
  });

  const volSlider = document.getElementById("volumeStep");
  const volVal = document.getElementById("volumeStepVal");
  if (volSlider && volVal) volSlider.addEventListener("input", () => {
    volVal.innerText = volSlider.value + "%";
    currentSettings.volumeStep = parseInt(volSlider.value, 10);
    saveSettings();
  });

  const navSelect = document.getElementById("navModeSelect");
  if (navSelect) navSelect.addEventListener("change", (e) => {
    currentSettings.navMode = e.target.value;
    updateNavModeTip(e.target.value);
    show("piNavEmptyFolderRow", e.target.value === "tree");
    populateChecklist(cachedGroups, true);
    saveSettings();
  });

  const bindNavSel = (id, key, onAfter) => {
    const el = document.getElementById(id);
    if (el) el.addEventListener("change", (e) => {
      currentSettings[key] = e.target.value;
      if (onAfter) onAfter(e.target.value);
      saveSettings();
    });
  };
  bindNavSel("piNavSingle", "navSingleClick");
  bindNavSel("piNavDouble", "navDoubleClick");
  bindNavSel("piNavTriple", "navTripleClick");
  bindNavSel("piNavScroll", "navScrollAction");
  bindNavSel("piMmSingle", "mmSingleClick");
  bindNavSel("piMmDouble", "mmDoubleClick", (v) => { currentSettings.enableDoubleClickEdit = (v === "toggleEdit"); });
  bindNavSel("piMmTriple", "mmTripleClick");
  bindNavSel("piMmScroll", "mmScrollAction");
  bindNavSel("piNavEmptyFolder", "emptyFolderAction");
  bindNavSel("piMmEmptyFolder", "emptyFolderAction");
  bindNavSel("piMmSourceFallback", "sourceFallbackAction");

  const bindTimeout = (rangeId, valId) => {
    const r = document.getElementById(rangeId);
    const v = document.getElementById(valId);
    if (!r || !v) return;
    r.addEventListener("input", () => {
      v.innerText = r.value + "s";
      currentSettings.editTimeout = parseInt(r.value, 10);
      syncTimeoutSliders();
      saveSettings();
    });
  };
  bindTimeout("timeoutRange", "timeoutVal");
  bindTimeout("mmTimeoutRange", "mmTimeoutVal");

  const grpSel = document.getElementById("groupSelect");
  if (grpSel) grpSel.addEventListener("change", (e) => {
    currentSettings.groupId = e.target.value;
    currentSettings.groupName = e.target.options[e.target.selectedIndex]?.text || "";
    saveSettings();
  });

  const srcSel = document.getElementById("sourceSelect");
  if (srcSel) srcSel.addEventListener("change", (e) => {
    currentSettings.sourceId = e.target.value;
    currentSettings.sourceName = e.target.options[e.target.selectedIndex]?.text || "";
    saveSettings();
  });
}

function syncTimeoutSliders() {
  const val = currentSettings.editTimeout || 5;
  ["timeoutRange", "mmTimeoutRange"].forEach(id => {
    const el = document.getElementById(id);
    if (el) el.value = val;
  });
  ["timeoutVal", "mmTimeoutVal"].forEach(id => {
    const el = document.getElementById(id);
    if (el) el.innerText = val + "s";
  });
}

function updateNavModeTip(mode) {
  const tip = document.getElementById("navModeTip");
  if (!tip) return;
  if (mode === "tree") tip.innerText = "Turn to browse groups. Click to enter & view sources.";
  else if (mode === "groups") tip.innerText = "Turn to cycle groups. Click to mute/unmute.";
  else tip.innerText = "Turn to cycle sources directly. Click to mute/unmute.";
}

function ensureFilterInitialized(groups) {
  if (!groups || groups.length === 0 || !settingsLoaded) return;
  const allG = groups.map(g => g.id);
  const allS = groups.flatMap(g => (g.sources || []).map(s => s.id));

  if (!currentSettings.hasInitializedFilter) {
    if (isMultiMeterAction()) {
      currentSettings.selectedItems = groups.map(g => ({ type: "group", id: g.id, name: g.name }));
      currentSettings.selectedGroups = allG;
      currentSettings.selectedSources = [];
    } else {
      currentSettings.selectedGroups = allG;
      currentSettings.selectedSources = allS;
    }
    currentSettings.hasInitializedFilter = true;
    saveSettings();
  }
}

function syncUiFromSettings() {
  const grpSel = document.getElementById("groupSelect");
  if (grpSel && currentSettings.groupId) grpSel.value = currentSettings.groupId;

  const srcSel = document.getElementById("sourceSelect");
  if (srcSel && currentSettings.sourceId) srcSel.value = currentSettings.sourceId;

  const vs = document.getElementById("volumeStep");
  const vv = document.getElementById("volumeStepVal");
  if (vs) vs.value = currentSettings.volumeStep || 2;
  if (vv) vv.innerText = (currentSettings.volumeStep || 2) + "%";

  const navSel = document.getElementById("navModeSelect");
  if (navSel) {
    navSel.value = currentSettings.navMode || "tree";
    updateNavModeTip(navSel.value);
    show("piNavEmptyFolderRow", navSel.value === "tree");
  }

  const s1 = document.getElementById("piNavSingle"); if (s1) s1.value = currentSettings.navSingleClick || "enterExit";
  const s2 = document.getElementById("piNavDouble"); if (s2) s2.value = currentSettings.navDoubleClick || "openVolumeOverlay";
  const s3 = document.getElementById("piNavTriple"); if (s3) s3.value = currentSettings.navTripleClick || "none";
  const sc = document.getElementById("piNavScroll"); if (sc) sc.value = currentSettings.navScrollAction || "navigate";
  updateSegmentedUi("segCompanionKeyPi", currentSettings.companionKeyBehavior || "toggleMute");
  updateSegmentedUi("segCaptureModePi", currentSettings.captureMode || "focusToggle");

  const m1 = document.getElementById("piMmSingle"); if (m1) m1.value = currentSettings.mmSingleClick || "toggleMute";
  const m2 = document.getElementById("piMmDouble"); if (m2) m2.value = currentSettings.mmDoubleClick || (currentSettings.enableDoubleClickEdit === false ? "none" : "toggleEdit");
  const m3 = document.getElementById("piMmTriple"); if (m3) m3.value = currentSettings.mmTripleClick || "none";
  const msc = document.getElementById("piMmScroll"); if (msc) msc.value = currentSettings.mmScrollAction || "navigate";
  const nef = document.getElementById("piNavEmptyFolder"); if (nef) nef.value = currentSettings.emptyFolderAction || "none";
  const mef = document.getElementById("piMmEmptyFolder"); if (mef) mef.value = currentSettings.emptyFolderAction || "none";
  const msf = document.getElementById("piMmSourceFallback"); if (msf) msf.value = currentSettings.sourceFallbackAction || "none";

  syncTimeoutSliders();

  const ti = document.getElementById("customTitleInput");
  if (ti && currentSettings.customTitle !== undefined) ti.value = currentSettings.customTitle;

  updateSegmentedUi("segOrientation", currentSettings.orientation || "horizontal");
  updateSegmentedUi("segLayoutMode", currentSettings.layoutMode || "auto");
  updateSegmentedUi("segTextAlign", currentSettings.textAlign || "left");
  updateSegmentedUi("segTruncate", currentSettings.labelTruncateMode || "threeDot");
  updateSegmentedUi("segKeyClick", currentSettings.keyClickBehavior || "muteSelected");
  show("specificTargetRow", currentSettings.keyClickBehavior === "muteSpecific");

  const chkVol = document.getElementById("chkShowVolPct");
  if (chkVol) {
    chkVol.checked = currentSettings.showVolumePercent === true;
    show("piVolPctRow", chkVol.checked);
  }

  const volPosSel = document.getElementById("piVolPctPos");
  if (volPosSel) volPosSel.value = currentSettings.volumePercentPosition || "opposite";

  const vfscEl = document.getElementById("piVolFontScale");
  const vfscVal = document.getElementById("piVolFontScaleVal");
  if (vfscEl && vfscVal) {
    const vfsc = currentSettings.volumePercentFontScale || 100;
    vfscEl.value = vfsc;
    vfscVal.innerText = vfsc + "%";
  }

  const chkTick = document.getElementById("chkVolumeTick");
  if (chkTick) chkTick.checked = currentSettings.showVolumeTick !== false;

  const fscEl = document.getElementById("piFontScale");
  const fscVal = document.getElementById("piFontScaleVal");
  if (fscEl && fscVal) {
    const fsc = currentSettings.labelFontScale || 100;
    fscEl.value = fsc;
    fscVal.innerText = fsc + "%";
  }

  const chkDbl = document.getElementById("chkDoubleClickEdit");
  if (chkDbl) {
    chkDbl.checked = currentSettings.enableDoubleClickEdit !== false;
    show("mmTimeoutRow", chkDbl.checked);
  }

  normalizeClickTargets();
  updateCheckboxesCheckedState();
  updateChecklistTitleCount();
}

function getSelectedIdSets() {
  if (isMultiMeterAction() && Array.isArray(currentSettings.selectedItems)) {
    const grp = new Set();
    const src = new Set();
    currentSettings.selectedItems.forEach(it => {
      if (it.type === "group") grp.add(it.id);
      else src.add(it.id);
    });
    return { grp, src };
  }
  return {
    grp: new Set(Array.isArray(currentSettings.selectedGroups) ? currentSettings.selectedGroups : []),
    src: new Set(Array.isArray(currentSettings.selectedSources) ? currentSettings.selectedSources : [])
  };
}

function updateCheckboxesCheckedState() {
  const { grp, src } = getSelectedIdSets();
  const cap = getKeyCap();
  const totalSelected = isMultiMeterAction() && Array.isArray(currentSettings.selectedItems)
    ? currentSettings.selectedItems.length
    : 0;
  const atCap = currentAction === ACTION_MULTIMETER_KEY && totalSelected >= cap;

  document.querySelectorAll('input[type="checkbox"][data-kind="group"]').forEach(chk => {
    chk.checked = grp.has(chk.getAttribute("data-id"));
    chk.disabled = atCap && !chk.checked;
  });
  document.querySelectorAll('input[type="checkbox"][data-kind="source"]').forEach(chk => {
    chk.checked = src.has(chk.getAttribute("data-id"));
    chk.disabled = atCap && !chk.checked;
  });
  updateChecklistTitleCount();
}

function requestSourcesFromPlugin() {
  if (websocket && websocket.readyState === WebSocket.OPEN) {
    websocket.send(JSON.stringify({
      event: "sendToPlugin",
      action: currentAction,
      context: currentContext,
      payload: { request: "requestSources" }
    }));
  }
}

function buildStructureFp(groups, mode) {
  return mode + "::" + (groups || []).map(g =>
    `${g.id}:${g.name}:[${(g.sources || []).map(s => `${s.id}:${s.name}`).join(",")}]`
  ).join("|");
}

function populateDropdowns(groups) {
  if (!groups) return;
  const groupSel = document.getElementById("groupSelect");
  const sourceSel = document.getElementById("sourceSelect");
  if (!groupSel || !sourceSel) return;

  groupSel.innerHTML = "";
  sourceSel.innerHTML = "";
  if (groups.length === 0) {
    groupSel.innerHTML = '<option value="">(No Groups)</option>';
    sourceSel.innerHTML = '<option value="">(No Groups)</option>';
    return;
  }

  let totalSources = 0;
  groups.forEach(g => {
    const optG = document.createElement("option");
    optG.value = g.id;
    optG.innerText = g.name;
    if (g.id === currentSettings.groupId) optG.selected = true;
    groupSel.appendChild(optG);

    (g.sources || []).forEach(s => {
      totalSources++;
      const optS = document.createElement("option");
      optS.value = s.id;
      optS.innerText = `${s.name} (${g.name})`;
      if (s.id === currentSettings.sourceId || (!currentSettings.sourceId && totalSources === 1)) {
        optS.selected = true;
      }
      sourceSel.appendChild(optS);
    });
  });

  if (totalSources === 0) {
    sourceSel.innerHTML = '<option value="">(No sources)</option>';
  }
}

function populateSpecificTargetDropdown(groups) {
  const box = document.getElementById("specificTargetsBox");
  const badge = document.getElementById("specificCountBadge");
  if (!box || !groups) return;
  normalizeClickTargets();
  const targets = currentSettings.clickTargets || [];
  if (badge) badge.innerText = `${targets.length} selected`;

  box.innerHTML = "";
  const isSelected = (type, id) => targets.some(t => t.type === type && t.id === id);

  groups.forEach(g => {
    const gRow = document.createElement("div");
    gRow.className = "grp-row";
    const gChk = document.createElement("input");
    gChk.type = "checkbox";
    gChk.id = `ct_grp_${g.id}`;
    gChk.checked = isSelected("group", g.id);
    gChk.addEventListener("change", () => onClickTargetToggled("group", g.id, g.name, gChk.checked));
    const gLbl = document.createElement("label");
    gLbl.htmlFor = gChk.id;
    gLbl.innerText = `📁 ${g.name}`;
    gRow.appendChild(gChk);
    gRow.appendChild(gLbl);
    box.appendChild(gRow);

    if (g.sources && g.sources.length > 0) {
      const sWrap = document.createElement("div");
      sWrap.className = "src-wrap";
      g.sources.forEach(s => {
        const sRow = document.createElement("div");
        sRow.className = "src-row";
        const sChk = document.createElement("input");
        sChk.type = "checkbox";
        sChk.id = `ct_src_${s.id}`;
        sChk.checked = isSelected("source", s.id);
        sChk.addEventListener("change", () => onClickTargetToggled("source", s.id, s.name, sChk.checked));
        const sLbl = document.createElement("label");
        sLbl.htmlFor = sChk.id;
        sLbl.innerText = s.name;
        sRow.appendChild(sChk);
        sRow.appendChild(sLbl);
        sWrap.appendChild(sRow);
      });
      box.appendChild(sWrap);
    }
  });
}

function onClickTargetToggled(type, id, name, checked) {
  normalizeClickTargets();
  let arr = [...(currentSettings.clickTargets || [])];
  if (checked) {
    if (!arr.some(x => x.type === type && x.id === id)) arr.push({ type, id, name });
  } else {
    arr = arr.filter(x => !(x.type === type && x.id === id));
  }
  currentSettings.clickTargets = arr;
  const badge = document.getElementById("specificCountBadge");
  if (badge) badge.innerText = `${arr.length} selected`;
  saveSettings();
}

function populateChecklist(groups, forceRebuild = false) {
  const container = document.getElementById("checklistContainer");
  if (!container || !groups) return;

  if (groups.length === 0) {
    container.innerHTML = '<div style="color:var(--muted); font-size:10px; padding:4px;">No groups in WeWill VBAN.</div>';
    lastStructureFp = "";
    return;
  }

  let mode = "tree";
  if (currentAction === ACTION_NAVIGATOR) mode = currentSettings.navMode || "tree";

  const fp = buildStructureFp(groups, mode);
  if (!forceRebuild && fp === lastStructureFp && container.children.length > 0) {
    updateCheckboxesCheckedState();
    return;
  }
  lastStructureFp = fp;
  container.innerHTML = "";

  const { grp, src } = getSelectedIdSets();

  groups.forEach(g => {
    const wrap = document.createElement("div");

    if (mode === "sources") {
      const hdr = document.createElement("div");
      hdr.className = "grp-ro";
      hdr.innerText = `📁 ${g.name}`;
      wrap.appendChild(hdr);
    } else {
      const row = document.createElement("div");
      row.className = "grp-row";
      const chk = document.createElement("input");
      chk.type = "checkbox";
      chk.id = `grp_${g.id}`;
      chk.setAttribute("data-kind", "group");
      chk.setAttribute("data-id", g.id);
      chk.checked = grp.has(g.id);
      chk.addEventListener("change", () => onItemToggled("group", g.id, g.name, chk.checked));
      const lbl = document.createElement("label");
      lbl.htmlFor = chk.id;
      lbl.innerText = `📁 ${g.name}`;
      row.appendChild(chk);
      row.appendChild(lbl);
      wrap.appendChild(row);
    }

    if (mode !== "groups" && g.sources && g.sources.length > 0) {
      const sList = document.createElement("div");
      sList.className = "src-wrap";
      g.sources.forEach(s => {
        const sRow = document.createElement("div");
        sRow.className = "src-row";
        const chkS = document.createElement("input");
        chkS.type = "checkbox";
        chkS.id = `src_${s.id}`;
        chkS.setAttribute("data-kind", "source");
        chkS.setAttribute("data-id", s.id);
        chkS.checked = src.has(s.id);
        chkS.addEventListener("change", () => onItemToggled("source", s.id, s.name, chkS.checked));
        const lblS = document.createElement("label");
        lblS.htmlFor = chkS.id;
        lblS.innerText = s.name;
        sRow.appendChild(chkS);
        sRow.appendChild(lblS);
        sList.appendChild(sRow);
      });
      wrap.appendChild(sList);
    }

    container.appendChild(wrap);
  });
}

function onItemToggled(type, id, name, checked) {
  if (isMultiMeterAction()) {
    let items = Array.isArray(currentSettings.selectedItems) ? [...currentSettings.selectedItems] : [];
    if (checked) {
      if (currentAction === ACTION_MULTIMETER_KEY && items.length >= MAX_KEY_METER_ITEMS) {
        updateCheckboxesCheckedState();
        return;
      }
      if (!items.some(x => x.type === type && x.id === id)) {
        items.push({ type, id, name });
      }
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
  updateCheckboxesCheckedState();
  saveSettings();
}

function selectAllCheckboxes(selectAll) {
  let mode = currentAction === ACTION_NAVIGATOR ? (currentSettings.navMode || "tree") : "tree";
  const allG = (cachedGroups || []).map(g => g.id);
  const allS = (cachedGroups || []).flatMap(g => (g.sources || []).map(s => s.id));

  if (isMultiMeterAction()) {
    if (selectAll) {
      const items = [];
      (cachedGroups || []).forEach(g => {
        (g.sources || []).forEach(s => items.push({ type: "source", id: s.id, name: s.name }));
      });
      const base = items.length > 0 ? items : (cachedGroups || []).map(g => ({ type: "group", id: g.id, name: g.name }));
      const capped = currentAction === ACTION_MULTIMETER_KEY ? base.slice(0, MAX_KEY_METER_ITEMS) : base;
      currentSettings.selectedItems = capped;
      currentSettings.selectedGroups = capped.filter(x => x.type === "group").map(x => x.id);
      currentSettings.selectedSources = capped.filter(x => x.type === "source").map(x => x.id);
    } else {
      currentSettings.selectedItems = [];
      currentSettings.selectedGroups = [];
      currentSettings.selectedSources = [];
    }
  } else if (mode === "groups") {
    currentSettings.selectedGroups = selectAll ? allG : [];
  } else if (mode === "sources") {
    currentSettings.selectedSources = selectAll ? allS : [];
  } else {
    currentSettings.selectedGroups = selectAll ? allG : [];
    currentSettings.selectedSources = selectAll ? allS : [];
  }

  currentSettings.hasInitializedFilter = true;
  updateCheckboxesCheckedState();
  saveSettings();
}

function setConnectedState(connected) {
  const dot = document.getElementById("statusDot");
  if (!dot) return;
  dot.classList.toggle("active", !!connected);
  dot.title = connected ? "WeWill VBAN Connected (Named Pipe)" : "Waiting for WeWill VBAN...";
}

function saveSettings() {
  if (websocket && websocket.readyState === WebSocket.OPEN && currentContext) {
    websocket.send(JSON.stringify({
      event: "setSettings",
      context: currentContext,
      payload: currentSettings
    }));

    websocket.send(JSON.stringify({
      event: "sendToPlugin",
      action: currentAction,
      context: currentContext,
      payload: { settings: currentSettings }
    }));
  }

  // Direct loopback sync so hardware keys/knobs update instantaneously even when StreamDock drops sendToPlugin
  if (editorSaveApiUrl) {
    fetch(`${editorSaveApiUrl}&skipPi=1`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(currentSettings)
    }).catch(() => {});
  }
}
