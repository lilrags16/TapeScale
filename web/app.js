(() => {
  "use strict";

  const API = "/api/v1";
  const sourceBrowserEndpoint = "/source-browser";
  const endpoints = {
    system: "/system",
    overview: "/overview",
    jobs: "/jobs",
    backupProfiles: "/backup-profiles",
    backupRuns: "/backup-runs",
    media: "/media",
    mediaPools: "/media-pools",
    drives: "/drives",
    locations: "/locations",
    movements: "/movements",
    verification: "/verification",
    recoveryPoints: "/recovery-points",
    preflight: "/preflight",
    qualification: "/qualification",
    qualificationRuns: "/qualification/runs",
    recoveryProfiles: "/recovery-exercises/profiles",
    recoveryExercises: "/recovery-exercises",
    restoreRehearsals: "/restore-rehearsals",
    nativeRestores: "/native-restores"
  };
  const routes = new Set(["overview", "recovery-lab", "jobs", "restore", "movements", "tapes", "drives", "verification", "settings"]);
  const RECOVERY_PHASES = [
    { name: "Preflight", detail: "Bind source, drive, and tape", aliases: ["queued", "started", "preparing", "preflight"] },
    { name: "Inventory", detail: "Hash the immutable fixture", aliases: ["inventorying", "manifesting", "manifest", "source_manifest"] },
    { name: "Write tape", detail: "Full single-tape backup", aliases: ["writing", "backup", "engine_write"] },
    { name: "Write complete", detail: "Close the native archive volume", aliases: ["written", "finalizing"] },
    { name: "Read tape", detail: "Decode from physical media", aliases: ["verifying", "reading", "readback"] },
    { name: "Restore", detail: "Extract to isolated destination", aliases: ["restoring", "restored", "restored_manifest"] },
    { name: "Compare", detail: "Match source and restore", aliases: ["validating", "comparing", "comparison"] },
    { name: "Proven", detail: "Retain recovery evidence", aliases: ["passed", "verified", "completed", "complete"] }
  ];
  const RECOVERY_TERMINAL_STATES = new Set(["passed", "verified", "completed", "complete", "failed", "blocked", "interrupted", "cancelled", "canceled"]);
  const BACKUP_PHASES = [
    { name: "Confirm first tape", detail: "Choose the first archive volume", aliases: ["waiting_for_media"] },
    { name: "Preflight", detail: "Validate source, catalog, drive, tape, and staging path", aliases: ["queued", "media_assigned", "preparing"] },
    { name: "Inventory", detail: "Hash files and build the recovery manifest", aliases: ["inventorying", "manifesting", "source_manifest", "source_inventory"] },
    { name: "Build archive packs", detail: "Build and test bounded DAR packs", aliases: ["native_packing", "packing", "packing_pack", "refilling_spool", "native_pack_packing", "native_spool_refill", "producer_started", "producer_resumed"] },
    { name: "Validate pack", detail: "Check each completed pack before tape", aliases: ["native_validating", "validating", "validating_pack", "hashing_pack", "native_pack_validating"] },
    { name: "Write & reclaim", detail: "Stream validated packs; reclaim after durable filemarks", aliases: ["writing", "backup_write", "media_write_started", "engine_dispatched", "native_pack_write", "native_volume_write", "native_pack_readback", "native_volume_readback", "native_spool_reclaimed", "waiting_for_next_media", "next_media", "media_required", "verifying", "reading", "readback", "full_readback"] },
    { name: "Finalize", detail: "Seal the pack set and confirm the source", aliases: ["written", "finalizing", "native_archive_seal", "native_set_seal", "source_stability_check", "final_source_check"] },
    { name: "Protected", detail: "Retain recovery evidence", aliases: ["verified", "passed", "completed", "complete"] }
  ];
  const BACKUP_TERMINAL_STATES = new Set(["verified", "passed", "completed", "complete", "failed", "blocked", "interrupted", "cancelled", "canceled"]);
  const LEGACY_BACKUP_PHASES = [
    { name: "Confirm first tape", detail: "Choose the first archive volume", aliases: ["waiting_for_media"] },
    { name: "Preflight", detail: "Validate source, catalog, drive, tape, and staging path", aliases: ["queued", "media_assigned", "preparing"] },
    { name: "Inventory", detail: "Hash files and build the recovery manifest", aliases: ["inventorying", "manifesting", "source_manifest", "source_inventory"] },
    { name: "Stage complete archive", detail: "Build the entire DAR archive on disk; tape remains idle", aliases: ["native_packing", "packing", "packing_pack", "refilling_spool", "native_pack_packing", "native_spool_refill", "producer_started", "producer_resumed"] },
    { name: "Validate staged archive", detail: "Check the complete staged archive before tape moves", aliases: ["native_validating", "validating", "validating_pack", "hashing_pack", "native_pack_validating"] },
    { name: "Write tape", detail: "Copy the complete staged archive to tape", aliases: ["writing", "backup_write", "media_write_started", "engine_dispatched", "native_pack_write", "native_volume_write", "waiting_for_next_media", "next_media", "media_required"] },
    { name: "Read back", detail: "Verify the physical tape", aliases: ["verifying", "reading", "readback", "full_readback", "native_pack_readback", "native_volume_readback", "source_stability_check", "final_source_check"] },
    { name: "Protected", detail: "Retain recovery evidence", aliases: ["verified", "passed", "completed", "complete"] }
  ];
  const BACKUP_RECORD_PROGRESS_BASES = new Set([
    "bacula_job_files_over_manifest_entries",
    "bacula_job_files_over_backup_job_files",
    "bacula_job_files_over_selected_manifest_entries",
    "native_archive_slices_or_entries"
  ]);
  const state = {
    route: "overview",
    loading: true,
    refreshing: false,
    settingsTab: "preflight",
    data: {
      system: null,
      overview: { summary: { protected_sources: 0, active_jobs: 0, required_actions: 0 }, sources: [], actions: [], actions_total: 0, actions_returned: 0, actions_truncated: false },
      jobs: [],
      backupProfiles: [],
      backupRuns: [],
      backupRunDetails: {},
      backupMediaReadiness: {},
      media: [],
      mediaPools: [],
      mediaDetails: {},
      mediaReuseEvaluations: {},
      drives: [],
      slots: [],
      driveOperations: [],
      locations: [],
      movements: [],
      movementDetails: {},
      verification: [],
      recoveryPoints: [],
      preflight: null,
      qualification: null,
      qualificationRuns: [],
      recoveryProfiles: [],
      recoveryExercises: [],
      recoveryExerciseDetails: {},
      recoveryPointDetails: {},
      restoreRehearsals: [],
      nativeRestores: [],
      restoreRehearsalDetails: {},
      restoreMediaReadiness: {}
    },
    received: new Set(),
    errors: {},
    qualificationPollTimer: null,
    recoveryExercisePollTimer: null,
    restoreRehearsalPollTimer: null,
    nativeRestorePollTimer: null,
    restoreMediaModalToken: 0,
    backupRunPollTimer: null,
    backupReadinessModalToken: 0,
    pendingBackupSetup: null,
    selectedBackupRunId: null,
    deletedBackupRunIds: new Set(),
    backupRunDetailLoading: new Set(),
    backupQuery: "",
    backupStateFilter: "all",
    selectedRecoveryExerciseId: null,
    selectedRecoveryPointId: null,
    selectedRestoreRehearsalId: null,
    selectedMovementId: null,
    selectedMediaId: null,
    mediaQuery: "",
    mediaPoolFilter: "all",
    mediaStatusFilter: "all",
    mediaLocationFilter: "all",
    mediaIdentityFilter: "all",
    mediaHealthFilter: "all",
    mediaProtectionFilter: "all",
    mediaDetailLoading: new Set(),
    mediaReuseLoading: new Set(),
    mediaReuseDriveByMedia: {},
    mediaReuseEvaluatedAt: {},
    recoveryPointQuery: "",
    recoveryPointStatus: "all",
    recoveryPointRepresentation: "all",
    recoveryPointDetailLoading: new Set(),
    recoveryFileBrowsers: {},
    recoveryFileBrowserOpen: new Set(),
    recoveryFileBrowserLoading: new Set(),
    recoveryFileBrowserErrors: {},
    recoveryFileBrowserRequests: {},
    recoveryFileBrowserCapabilities: {},
    recoveryRestoreSelections: {},
    restoreRehearsalDetailLoading: new Set(),
    movementDetailLoading: new Set(),
    restorePlanDrafts: {},
    restorePlans: {}
  };

  const main = document.querySelector("#main-content");
  const modalLayer = document.querySelector("#modal-layer");
  const drawerLayer = document.querySelector("#drawer-layer");
  const shell = document.querySelector("#app-shell");
  const live = document.querySelector("#live-region");
  let modalReturnFocus = null;
  let sourceBrowserRequest = 0;
  let sourceBrowserPath = "";
  let sourceBrowserReadOnly = null;
  let sourceBrowserSelectable = false;
  let sourceBrowserTarget = {
    inputId: "backup-source-subpath",
    panelId: "backup-source-browser",
    summaryId: "backup-source-selection",
    nameId: "backup-profile-name"
  };

  function esc(value) {
    return String(value == null ? "" : value)
      .replaceAll("&", "&amp;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;")
      .replaceAll('"', "&quot;")
      .replaceAll("'", "&#039;");
  }

  function pick(object, ...keys) {
    if (!object || typeof object !== "object") return null;
    for (const key of keys) {
      if (object[key] !== undefined && object[key] !== null && object[key] !== "") return object[key];
    }
    return null;
  }

  function list(payload, key) {
    return payload && Array.isArray(payload[key]) ? payload[key] : [];
  }

  function count(value) {
    const parsed = Number(value);
    return Number.isFinite(parsed) && parsed >= 0 ? parsed : 0;
  }

  function label(value) {
    return value == null || value === "" ? "Not reported" : String(value);
  }

  function human(value) {
    return String(value).replace(/([a-z0-9])([A-Z])/g, "$1 $2").replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
  }

  function date(value) {
    if (!value) return "Not reported";
    const parsed = new Date(value);
    return Number.isNaN(parsed.getTime()) ? String(value) : parsed.toLocaleString();
  }

  function bytes(value) {
    const amount = Number(value);
    if (!Number.isFinite(amount) || amount < 0) return "Not reported";
    if (amount === 0) return "0 B";
    const units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    const unit = Math.min(Math.floor(Math.log(amount) / Math.log(1024)), units.length - 1);
    return (amount / Math.pow(1024, unit)).toFixed(unit ? 1 : 0) + " " + units[unit];
  }

  function status(value) {
    const text = label(value);
    const tone = String(value || "").toLowerCase().replace(/[^a-z]+/g, "-");
    return '<span class="status ' + esc(tone) + '">' + esc(text) + "</span>";
  }

  function recordId(record) {
    return String(pick(record, "id", "uuid", "job_id", "external_id", "stable_id", "internal_label", "label", "name") || "");
  }

  function normalize(key, payload) {
    if (key === "overview") {
      const raw = payload && typeof payload === "object" ? payload : {};
      const summary = raw.summary && typeof raw.summary === "object" ? raw.summary : {};
      const actions = list(raw, "actions");
      const requiredActions = Math.max(count(pick(summary, "required_actions", "requiredActions")), actions.length);
      const actionsTotal = Math.max(count(pick(raw, "actions_total", "actionsTotal")), requiredActions);
      return Object.assign({}, raw, {
        summary: {
          protected_sources: count(pick(summary, "protected_sources", "protectedSources")),
          active_jobs: count(pick(summary, "active_jobs", "activeJobs")),
          required_actions: actionsTotal
        },
        sources: list(raw, "sources"),
        actions,
        actions_total: actionsTotal,
        actions_returned: actions.length,
        actions_truncated: pick(raw, "actions_truncated", "actionsTruncated") === true || actions.length < actionsTotal
      });
    }
    if (key === "jobs") return list(payload, "jobs");
    if (key === "backupProfiles") return list(payload, "profiles");
    if (key === "backupRuns") return list(payload, "runs").filter((run) => !state.deletedBackupRunIds || !state.deletedBackupRunIds.has(recordId(run)));
    if (key === "media") return list(payload, "media");
    if (key === "mediaPools") {
      const pools = list(payload, "pools");
      return pools.length ? pools : list(payload, "media_pools");
    }
    if (key === "locations") return list(payload, "locations");
    if (key === "movements") return list(payload, "movements");
    if (key === "verification") return list(payload, "verification");
    if (key === "recoveryPoints") return list(payload, "recovery_points");
    if (key === "qualificationRuns") return list(payload, "runs");
    if (key === "recoveryProfiles") return list(payload, "profiles");
    if (key === "recoveryExercises") {
      const exercises = list(payload, "exercises");
      return exercises.length ? exercises : list(payload, "runs");
    }
    if (key === "nativeRestores") {
      if (!Array.isArray(payload?.restores)) throw new Error("The restore list could not be read.");
      return payload.restores;
    }
    if (key === "restoreRehearsals") {
      const rehearsals = list(payload, "rehearsals");
      return rehearsals.length ? rehearsals : list(payload, "runs");
    }
    if (key === "drives") {
      return { drives: list(payload, "drives"), slots: list(payload, "slots"), operations: list(payload, "operations") };
    }
    return payload && typeof payload === "object" ? payload : null;
  }

  function errorMessage(error) {
    const payload = error && error.payload;
    return label(
      pick(payload, "message", "detail") ||
      (payload && typeof payload.error === "string" ? payload.error : null) ||
      pick(payload && payload.error, "message", "detail") ||
      (error && error.message)
    );
  }

  async function request(path, options) {
    const response = await fetch(API + path, Object.assign({
      headers: { Accept: "application/json" },
      cache: "no-store"
    }, options || {}));
    let payload = null;
    try {
      payload = await response.json();
    } catch (_) {
      payload = null;
    }
    if (!response.ok) {
      const error = new Error("Request failed with HTTP " + response.status);
      error.payload = payload;
      error.status = response.status;
      throw error;
    }
    return payload;
  }

  async function loadOne(key) {
    try {
      const normalized = normalize(key, await request(endpoints[key]));
      if (key === "media" || key === "drives") invalidateMediaReuseEvaluations();
      if (key === "drives") {
        state.data.drives = normalized.drives;
        state.data.slots = normalized.slots;
        state.data.driveOperations = normalized.operations;
      } else {
        state.data[key] = normalized;
      }
      state.received.add(key);
      delete state.errors[key];
    } catch (error) {
      state.errors[key] = error;
    }
  }

  async function loadAll(initial) {
    if (initial) state.loading = true;
    else state.refreshing = true;
    updateChrome();
    render();
    await Promise.all(Object.keys(endpoints).map(loadOne));
    if (state.route === "recovery-lab") {
      const exercise = selectedRecoveryExercise();
      if (exercise && recordId(exercise)) await loadRecoveryExerciseDetail(recordId(exercise));
    }
    if (state.route === "restore") {
      const point = selectedRecoveryPoint();
      if (point && recordId(point)) await loadRecoveryPointDetail(recordId(point), !initial);
      const rehearsal = selectedRestoreRehearsal();
      if (rehearsal && recordId(rehearsal)) await loadRestoreRehearsalDetail(recordId(rehearsal), !initial);
    }
    if (state.route === "movements") {
      const movement = selectedMovement();
      if (movement && recordId(movement)) await loadMovementDetail(recordId(movement), !initial);
    }
    if (state.route === "tapes") {
      const media = selectedMedia();
      if (media && recordId(media)) await loadMediaDetail(recordId(media), !initial);
    }
    if (state.route === "jobs") {
      const requestedId = backupRunRouteId();
      const run = selectedBackupRun();
      const id = requestedId || recordId(run);
      if (id) await loadBackupRunDetail(id, !initial);
    }
    state.loading = false;
    state.refreshing = false;
    updateChrome();
    render();
    scheduleQualificationPoll();
    scheduleRecoveryExercisePoll();
    scheduleRestoreRehearsalPoll();
    scheduleNativeRestorePoll();
    scheduleBackupRunPoll();
  }

  function routeRefreshKeys(route) {
    const groups = {
      overview: ["overview", "backupProfiles", "backupRuns", "media", "drives", "recoveryPoints", "recoveryExercises"],
      jobs: ["backupProfiles", "backupRuns", "media", "drives", "recoveryPoints"],
      restore: ["recoveryPoints", "restoreRehearsals", "nativeRestores", "media", "drives"],
      movements: ["movements", "media", "locations"],
      tapes: ["media", "mediaPools", "locations", "verification", "recoveryPoints", "drives"],
      drives: ["drives", "qualification", "qualificationRuns"],
      verification: ["verification", "recoveryPoints", "media"],
      "recovery-lab": ["recoveryProfiles", "recoveryExercises", "drives", "media", "qualification", "qualificationRuns"],
      settings: ["system", "overview", "preflight", "qualification", "qualificationRuns", "drives", "media", "locations"]
    };
    return groups[route] || ["overview"];
  }

  async function refreshCurrentRoute() {
    state.refreshing = true;
    updateChrome();
    render();
    await Promise.all(routeRefreshKeys(state.route).map(loadOne));
    if (state.route === "recovery-lab") {
      const exercise = selectedRecoveryExercise();
      if (exercise && recordId(exercise)) await loadRecoveryExerciseDetail(recordId(exercise), true);
    } else if (state.route === "restore") {
      const point = selectedRecoveryPoint();
      if (point && recordId(point)) await loadRecoveryPointDetail(recordId(point), true);
      const rehearsal = selectedRestoreRehearsal();
      if (rehearsal && recordId(rehearsal)) await loadRestoreRehearsalDetail(recordId(rehearsal), true);
    } else if (state.route === "movements") {
      const movement = selectedMovement();
      if (movement && recordId(movement)) await loadMovementDetail(recordId(movement), true);
    } else if (state.route === "tapes") {
      const media = selectedMedia();
      if (media && recordId(media)) await loadMediaDetail(recordId(media), true);
    } else if (state.route === "jobs") {
      const id = backupRunRouteId() || recordId(selectedBackupRun());
      if (id) await loadBackupRunDetail(id, true, false);
    }
    state.refreshing = false;
    updateChrome();
    render();
    scheduleQualificationPoll();
    scheduleRecoveryExercisePoll();
    scheduleRestoreRehearsalPoll();
    scheduleNativeRestorePoll();
    scheduleBackupRunPoll();
  }

  function setBadge(id, value) {
    const element = document.querySelector(id);
    if (!element) return;
    const visible = Number(value) > 0;
    element.textContent = visible ? String(value) : "0";
    element.hidden = !visible;
  }

  function updateChrome() {
    const failures = Object.keys(state.errors).length;
    const successes = state.received.size;
    const health = document.querySelector("#service-health");
    const dot = health && health.querySelector(".health-dot");
    const strong = health && health.querySelector("strong");
    const small = health && health.querySelector("small");
    if (dot) dot.className = "health-dot" + (failures ? (successes ? " warning" : " failed") : "");
    if (strong) strong.textContent = state.loading ? "Connecting" : failures ? (successes ? "Partially connected" : "API unavailable") : "Connected";
    const mode = pick(state.data.overview, "mode");
    if (small) small.textContent = state.loading ? "Waiting for API" : mode === "unconfigured" ? "Not configured" : failures ? failures + " endpoint" + (failures === 1 ? "" : "s") + " unavailable" : "API ready";
    const version = document.querySelector("#app-version");
    if (version) version.textContent = label(pick(state.data.system, "version"));
    const site = document.querySelector("#site-name");
    const siteObject = pick(state.data.overview, "site");
    if (site) site.textContent = String(pick(state.data.overview, "site_name", "siteName") || pick(siteObject, "name") || "Local site");
    const checks = state.data.preflight;
    const preflight = document.querySelector("#preflight-status");
    if (preflight) preflight.textContent = label(pick(checks, "status") || "Setup pending");
    const preflightDot = document.querySelector(".system-pill .health-dot");
    const preflightState = String(pick(checks, "status") || "").toLowerCase();
    if (preflightDot) preflightDot.className = "health-dot" + (/fail|block|error/.test(preflightState) ? " failed" : /warn|attention|pending/.test(preflightState) ? " warning" : "");
    const backupWork = backupWorkItems();
    setBadge("#nav-job-count", backupWork.length);
    setBadge("#mobile-backup-count", backupWork.length);
    const mobileBackups = document.querySelector('.mobile-nav [data-route="jobs"]');
    if (mobileBackups) mobileBackups.setAttribute("aria-label", backupWork.length ? "Backups, " + backupWork.length + " current item" + (backupWork.length === 1 ? "" : "s") : "Backups");
    setBadge("#nav-move-count", state.data.movements.filter((movement) => !movementTerminal(movement)).length);
    setBadge("#nav-recovery-count", state.data.recoveryExercises.filter(recoveryExerciseActive).length);
    const actionCount = managementActionCount();
    setBadge("#notification-badge", actionCount);
    setBadge("#mobile-action-count", actionCount);
    const mobileMore = document.querySelector('.mobile-nav [data-action="open-nav"]');
    if (mobileMore) mobileMore.setAttribute("aria-label", actionCount ? "Open all navigation, " + actionCount + " current item" + (actionCount === 1 ? "" : "s") : "Open all navigation");
    const notification = document.querySelector(".notification-button");
    if (notification) notification.setAttribute("aria-label", actionCount ? "Open notifications, " + actionCount + " current item" + (actionCount === 1 ? "" : "s") : "Open notifications");
  }

  function pageHead(title, description, actions) {
    return '<div class="page-head"><div class="page-title-block"><h1>' + esc(title) + '</h1><p>' + esc(description) + '</p></div><div class="page-actions">' + (actions || "") + "</div></div>";
  }

  function refreshButton() {
    return '<button class="button button-quiet" type="button" data-action="refresh"' + (state.refreshing ? " disabled" : "") + ">" + (state.refreshing ? "Refreshing…" : "Refresh") + "</button>";
  }

  function noticeFor(key) {
    const error = state.errors[key];
    if (!error) return state.refreshing ? '<div class="notice info"><span class="notice-icon" aria-hidden="true">↻</span><div class="notice-copy"><strong>Refreshing</strong><span>Requesting current data from TapeScale.</span></div></div>' : "";
    return '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load ' + esc(human(key)) + '</strong><span>' + esc(errorMessage(error)) + '</span></div><button class="button button-small" type="button" data-action="refresh">Retry</button></div>';
  }

  function empty(title, message, action) {
    return '<div class="panel empty-state"><div class="empty-state-inner"><span class="empty-symbol" aria-hidden="true">○</span><h2>' + esc(title) + '</h2><p>' + esc(message) + '</p>' + (action || "") + "</div></div>";
  }

  function table(headers, rows) {
    return '<div class="panel table-panel"><div class="table-scroll"><table class="data-table"><thead><tr>' +
      headers.map((header) => "<th>" + esc(header) + "</th>").join("") +
      "</tr></thead><tbody>" + rows.join("") + "</tbody></table></div><div class=\"table-foot\">Showing " + rows.length + " record" + (rows.length === 1 ? "" : "s") + "</div></div>";
  }

  function cell(value) {
    return "<td>" + esc(label(value)) + "</td>";
  }

  function loading() {
    return '<div class="route-loading" role="status"><div class="loading-header"></div><div class="loading-grid"><span></span><span></span><span></span></div><div class="loading-table"></div></div>';
  }

  function safeActionRoute(action) {
    let value = String(pick(action, "route") || "").trim();
    if (!value) return null;
    value = value.replace(/^#?\/?/, "");
    if (!routes.has(value.split("/")[0])) return null;
    return "#" + value;
  }

  function renderActionItem(action) {
    const route = safeActionRoute(action);
    const stateValue = String(pick(action, "state", "status") || "attention");
    const symbol = stateValue.toLowerCase() === "running" ? "▶" : "!";
    const body = '<span class="action-symbol ' + esc(stateValue.toLowerCase()) + '" aria-hidden="true">' + symbol + '</span><span class="action-copy"><strong>' + esc(label(pick(action, "title", "label", "name"))) + '</strong><span>' + esc(label(pick(action, "detail", "message", "state"))) + '</span></span>' + (pick(action, "due_at", "due") ? '<time class="action-time">' + esc(date(pick(action, "due_at", "due"))) + "</time>" : "");
    return route ? '<li class="action-item action-item-routed"><a class="action-item-link" href="' + esc(route) + '">' + body + "</a></li>" : '<li class="action-item">' + body + "</li>";
  }

  function managementActions() {
    const derived = backupWorkItems().map((item) => ({
      id: "backup:" + recordId(item.run),
      title: item.title,
      detail: item.detail,
      state: item.kind === "failed" ? "failed" : item.kind === "waiting" ? "attention" : "running",
      due_at: pick(item.run, "started_at", "created_at"),
      route: "jobs/" + recordId(item.run),
      work_kind: item.kind,
      work_run: item.run,
      priority: item.kind === "waiting" ? 0 : item.kind === "failed" ? 2 : 3
    }));
    const server = (state.data.overview.actions || []).map((action) => Object.assign({}, action, { priority: 1 }));
    const seen = new Set();
    const deduplicated = derived.concat(server).filter((action) => {
      const route = String(pick(action, "route") || "").replace(/^#?\/?/, "");
      const id = String(pick(action, "id") || "");
      const key = route.includes("/") ? "route:" + route : id ? "id:" + route + ":" + id : [route, pick(action, "title"), pick(action, "detail")].join(":");
      if (!key || seen.has(key)) return false;
      seen.add(key);
      return true;
    });
    return deduplicated.map((action, index) => ({ action, index })).sort((left, right) => {
      return count(pick(left.action, "priority")) - count(pick(right.action, "priority")) || left.index - right.index;
    }).map((entry) => entry.action);
  }

  function managementActionCount() {
    const summary = state.data.overview.summary || {};
    const actionable = managementActions().filter((action) => pick(action, "state") !== "running").length;
    const hiddenServerActions = Math.max(0, count(pick(summary, "required_actions")) - (state.data.overview.actions || []).length);
    return actionable + hiddenServerActions;
  }

  function managementNeedsCount() {
    return managementActionCount();
  }

  function renderOverviewPrimaryAction(actions) {
    const first = actions[0];
    if (first) {
      const kind = String(pick(first, "work_kind") || "system");
      const waiting = kind === "waiting";
      const failed = kind === "failed";
      const active = kind === "active";
      const eyebrow = waiting ? "Operator action needed" : failed ? "Backup needs review" : active ? "Backup in progress" : "System action needed";
      const button = waiting ? "Continue backup" : failed ? "Review and retry" : active ? "View live progress" : "Review action";
      const route = safeActionRoute(first);
      const control = route ? '<a class="button button-primary" href="' + esc(route) + '">' + esc(button) + '</a>' : '<button class="button button-primary" type="button" data-action="notifications">Open notifications</button>';
      return '<section class="operator-hero ' + esc(kind) + '"><div class="operator-hero-copy"><span>' + esc(eyebrow) + '</span><h2>' + esc(label(pick(first, "title", "label", "name"))) + '</h2><p>' + esc(label(pick(first, "detail", "message", "state"))) + "</p></div>" + control + "</section>";
    }
    if (!state.data.backupProfiles.length) {
      return '<section class="operator-hero clear"><div class="operator-hero-copy"><span>Start here</span><h2>Choose the first snapshot to protect</h2><p>Pick an existing read-only ZFS snapshot, choose archive settings, then TapeScale will guide tape selection and verification.</p></div><button class="button button-primary" type="button" data-action="create-backup-profile">New backup</button></section>';
    }
    return '<section class="operator-hero clear"><div class="operator-hero-copy"><span>Operations clear</span><h2>No backup needs attention</h2><p>There is no running, tape-waiting, or unresolved latest attempt. Start another exact-snapshot backup when ready.</p></div><button class="button button-primary" type="button" data-action="create-backup-profile">New backup</button></section>';
  }

  function renderOverview() {
    const overview = state.data.overview;
    const items = backupWorkItems();
    const active = items.filter((item) => item.kind === "active").length;
    const prepared = state.data.media.filter((item) => mediaOperationalState(item) === "prepared_scratch").length;
    const latestProtected = orderedBackupRuns().find(backupRunSuccessful);
    const actions = managementActions();
    const needsYou = managementNeedsCount();
    const metric = (name, value, detail) => '<div class="metric"><span>' + esc(name) + '</span><strong>' + esc(value) + '</strong>' + (detail ? '<small>' + esc(detail) + '</small>' : "") + "</div>";
    let html = pageHead("Operations", "What needs attention now, what is moving, and what is ready for the next backup.", refreshButton()) + noticeFor("overview");
    html += renderOverviewPrimaryAction(actions);
    html += '<section class="panel metric-strip">' +
      metric("Needs you", needsYou, needsYou ? "Open the first item above" : "No unresolved latest attempt") +
      metric("Backups running", active, active ? "Live progress available" : "No active transfer") +
      metric("Prepared tapes", state.received.has("media") ? prepared : "—", "Ready scratch media") +
      metric("Latest protected", latestProtected ? date(pick(latestProtected, "finished_at", "created_at")) : "None", "Complete physical readback") +
      "</section>";
    if (items.length) html += '<section class="section operator-work"><div class="section-head"><div><h2>Backup work</h2><p>Waiting and running work, ordered by what needs the operator first.</p></div><a class="section-link" href="#jobs">Open Backup Center →</a></div><div class="backup-work-grid">' + items.slice(0, 4).map(renderBackupWorkCard).join("") + "</div></section>";
    html += '<div class="grid-2 section"><section class="panel"><div class="panel-head"><div><h2>Protected sources</h2><p>Sources with retained protection records.</p></div><a class="section-link" href="#restore">Open recovery vault →</a></div><div class="panel-body">';
    if (overview.sources.length) {
      html += '<ul class="detail-list">' + overview.sources.map((source) => "<li><span>" + esc(label(pick(source, "dataset_name", "name", "id"))) + "</span><strong>" + esc(label(pick(source, "recovery_status", "logical_root", "path", "dataset", "state", "status"))) + "</strong></li>").join("") + "</ul>";
    } else {
      html += '<p>No protected sources have been retained yet.</p>';
    }
    html += '</div></section><section class="panel"><div class="panel-head"><div><h2>Current work and alerts</h2><p>Running backups and required system actions in one queue.</p></div><button class="button button-small" type="button" data-action="notifications">Open all</button></div><div class="panel-body">';
    if (actions.length) {
      html += '<ul class="action-list">' + actions.slice(0, 5).map(renderActionItem).join("") + "</ul>";
      if (overview.actions_truncated) {
        html += '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Showing the first ' + esc(overview.actions.length) + ' of ' + esc(overview.actions_total) + ' required actions</strong><span>Resolve visible items or refresh as conditions change. The total includes additional actions not shown in this bounded overview.</span></div></div>';
      }
    } else {
      html += "<p>No backup or system action currently needs attention.</p>";
    }
    html += "</div></section></div>";
    html += '<section class="section overview-quick-actions"><a class="quick-action" href="#jobs"><span aria-hidden="true">▶</span><strong>Backups</strong><small>Start, continue, and review</small></a><a class="quick-action" href="#tapes"><span aria-hidden="true">▦</span><strong>Tapes</strong><small>Prepare media and inspect custody</small></a><a class="quick-action" href="#restore"><span aria-hidden="true">↶</span><strong>Restore</strong><small>Browse and recover retained files</small></a><a class="quick-action" href="#drives"><span aria-hidden="true">◉</span><strong>Hardware</strong><small>Drives, libraries, and readiness</small></a></section>';
    return html + renderRecoveryOverviewCallout();
  }

  function backupRunState(run) {
    return String(pick(run, "state", "status") || "queued").toLowerCase();
  }

  function backupMediaRequestPhase(source) {
    const request = objectValue(source, "media_request");
    return String(pick(request, "phase") || "").toLowerCase();
  }

  function backupMediaRequestState(source) {
    const request = objectValue(source, "media_request");
    return String(pick(request, "state") || "").toLowerCase();
  }

  function backupMediaIsReadback(source) {
    return backupMediaRequestPhase(source) === "full_readback";
  }

  function backupWaitingForOperator(run) {
    const waiting = backupRunState(run) === "waiting_for_media" || backupNeedsNextMedia(run);
    const requestState = backupMediaRequestState(run);
    return waiting && !["authorized", "loaded"].includes(requestState);
  }

  function backupRunStateLabel(run) {
    if (backupRunState(run) === "waiting_for_media" && backupMediaRequestState(run) === "authorized") return "Tape accepted";
    if (backupRunState(run) === "waiting_for_media" && backupMediaRequestState(run) === "loaded") return "Resuming";
    if (backupRunState(run) === "waiting_for_media" && backupMediaIsReadback(run)) return "Tape needed for readback";
    if (backupRunState(run) === "waiting_for_media" && backupNeedsNextMedia(run)) return "Next tape needed";
    const preparation = objectValue(objectValue(run, "result"), "preparation_progress");
    if (pick(preparation, "stage") === "source_stability_check") return "Confirming source snapshot";
    const labels = {
      queued: "Waiting to start",
      waiting_for_media: "Tape needed",
      waiting_for_next_media: "Next tape needed",
      next_media: "Next tape needed",
      media_required: "Next tape needed",
      preparing: "Validating backup inputs",
      inventorying: "Scanning and hashing files",
      writing: "Writing tape",
      written: "Write complete",
      finalizing: "Closing tape",
      verifying: "Reading tape back",
      verified: "Protected",
      passed: "Protected",
      completed: "Protected",
      complete: "Protected",
      blocked: "Needs attention",
      interrupted: "Interrupted",
      failed: "Failed",
      cancelled: "Cancelled",
      canceled: "Cancelled"
    };
    return labels[backupRunState(run)] || human(backupRunState(run));
  }

  function backupRunActive(run) {
    return !BACKUP_TERMINAL_STATES.has(backupRunState(run));
  }

  function backupNeedsNextMedia(run) {
    const runState = backupRunState(run);
    if (backupMediaIsReadback(run)) return false;
    if (["waiting_for_next_media", "next_media", "media_required"].includes(runState)) return true;
    const mediaRequest = objectValue(run, "media_request");
    const phase = String(pick(mediaRequest, "phase") || "").toLowerCase();
    if (phase === "next_media") return true;
    if (runState !== "waiting_for_media") return false;
    const sequence = Number(pick(mediaRequest, "volume_order", "volume_sequence", "media_sequence") ?? backupEvidenceValue(run, "next_volume_sequence", "volume_sequence", "media_sequence"));
    return Number.isInteger(sequence) && sequence > 1;
  }

  function backupCompressionMode(source) {
    const profile = source && pick(source, "profile_id", "backup_profile_id") ? backupProfileForRun(source) : null;
    const value = String(pick(source, "compression_mode", "compression") || pick(profile, "compression_mode", "compression") || "auto").toLowerCase();
    return value || "auto";
  }

  function backupCompressionSupported(source) {
    return ["auto", "none", "gzip", "zstd", "lz4", "lzo"].includes(backupCompressionMode(source));
  }

  function backupCompressionLabel(source) {
    const mode = backupCompressionMode(source);
    const resolved = String(backupEvidenceValue(source, "resolved_compression") || "").toLowerCase();
    if (!backupCompressionSupported(source)) return "Unsupported (" + mode + ")";
    if (mode === "auto") {
      if (resolved === "gzip") return "Automatic → GZIP1 (legacy)";
      if (resolved === "lz4") return "Automatic → LZ4 (fastest)";
      if (resolved === "lzo") return "Automatic → LZO (legacy)";
      return "Automatic → Zstandard level 1 (fast)";
    }
    if (mode === "gzip") return "GZIP6 (balanced)";
    if (mode === "zstd") return "Zstandard level 1 (fast)";
    if (mode === "lz4") return "LZ4 (fastest)";
    if (mode === "lzo") return "LZO (legacy)";
    return "No compression";
  }

  function backupDataDeliveryExplicit(source) {
    const profile = source && pick(source, "profile_id", "backup_profile_id") ? backupProfileForRun(source) : null;
    return pick(source, "data_delivery") || backupEvidenceValue(source, "data_delivery") || pick(profile, "data_delivery");
  }

  function backupDataDelivery(source) {
    return String(backupDataDeliveryExplicit(source) || "disk_spool").toLowerCase();
  }

  function backupDataDeliverySupported(source) {
    return ["direct", "disk_spool"].includes(backupDataDelivery(source));
  }

  function backupUsesLegacyWholeArchive(source) {
    const dataRun = source && typeof source === "object" && source.data_run && typeof source.data_run === "object" ? source.data_run : {};
    const identity = (...keys) => {
      const direct = pick(source, ...keys);
      if (direct !== null) return direct;
      const nested = pick(dataRun, ...keys);
      return nested !== null ? nested : backupEvidenceValue(source, ...keys);
    };
    const format = String(identity("format_version") || "").toLowerCase();
    const adapter = String(identity("adapter_version") || "").toLowerCase();
    const engine = String(identity("engine_name") || "").toLowerCase();
    const version = String(identity("engine_version") || "").toLowerCase();
    return format === "tapescale-native-v1"
      || adapter === "native-v1"
      || (engine === "tapescale native" && version === "1");
  }

  function backupDataDeliveryLabel(source) {
    const mode = backupDataDelivery(source);
    if (!backupDataDeliverySupported(source)) return "Unsupported (" + mode + ")";
    if (mode === "direct") return "Direct streaming (advanced)";
    if (backupUsesLegacyWholeArchive(source)) return "Legacy whole-archive staging";
    return backupDataDeliveryExplicit(source) ? "Bounded rolling staging" : "Staged delivery (legacy)";
  }

  function backupSpanningEnabled(source) {
    const profile = source && pick(source, "profile_id", "backup_profile_id") ? backupProfileForRun(source) : null;
    const explicit = pick(source, "spanning_enabled", "allow_media_spanning", "multi_volume") ?? pick(profile, "spanning_enabled", "allow_media_spanning", "multi_volume");
    return explicit === null ? true : explicit === true;
  }

  function backupRunVolumes(run) {
    const detail = backupRunDetail(run);
    const result = objectValue(run, "result");
    const evidence = objectValue(result, "evidence");
    const sources = [run, result, evidence, detail || {}];
    let values = [];
    for (const source of sources) {
      values = arrayValue(source, "volumes", "archive_volumes", "media_set", "volume_set", "media", "volume_labels");
      if (values.length) break;
    }
    const normalized = values.map((volume, index) => {
      if (typeof volume === "string") return { label: volume, sequence: index + 1 };
      return {
        label: String(pick(volume, "expected_cartridge_label", "cartridge_label", "engine_volume_name", "volume_name", "internal_label", "label") || "Tape " + (index + 1)),
        sequence: Number(pick(volume, "volume_order", "sequence", "volume_sequence", "media_sequence")) || index + 1,
        state: String(pick(volume, "state", "status") || "recorded")
      };
    }).sort((left, right) => left.sequence - right.sequence);
    const current = pick(run, "expected_cartridge_label", "cartridge_label") || backupEvidenceValue(run, "engine_volume_name", "volume_name", "expected_cartridge_label");
    if (current && !normalized.some((volume) => volume.label === String(current))) normalized.push({ label: String(current), sequence: normalized.length + 1, state: "current" });
    return normalized;
  }

  function backupTapeSummary(run) {
    const volumes = backupRunVolumes(run);
    if (volumes.length > 1) return volumes.length + " tapes";
    if (volumes.length === 1) return volumes[0].label;
    return backupNeedsNextMedia(run) || backupRunState(run) === "waiting_for_media" ? "Choose tape" : "Not assigned";
  }

  function backupNextVolumeSequence(run) {
    const mediaRequest = objectValue(run, "media_request");
    const explicit = Number(pick(mediaRequest, "volume_order", "volume_sequence", "media_sequence") ?? backupEvidenceValue(run, "next_volume_sequence", "volume_sequence", "media_sequence"));
    if (Number.isInteger(explicit) && explicit > 0) return explicit;
    return backupRunVolumes(run).length + 1;
  }

  function backupRunRouteId() {
    const parts = location.hash.slice(1).split("/");
    if (parts[0] !== "jobs" || !parts[1]) return null;
    try {
      return decodeURIComponent(parts.slice(1).join("/"));
    } catch (_) {
      return null;
    }
  }

  function backupRunRecord(run) {
    if (!run) return null;
    const id = recordId(run);
    const detail = state.data.backupRunDetails[id];
    const detailedRun = detail && (detail.run || detail.backup_run || detail.request || (recordId(detail) === recordId(run) ? detail : null));
    if (!detailedRun || typeof detailedRun !== "object") return run;
    const listIsTerminal = BACKUP_TERMINAL_STATES.has(backupRunState(run));
    const detailFailed = Boolean(state.errors && state.errors["backupRun:" + id]);
    const selected = state.selectedBackupRunId === id;
    if (listIsTerminal || detailFailed || !selected) return run;
    const merged = Object.assign({}, run, detailedRun);
    merged.result = Object.prototype.hasOwnProperty.call(detailedRun, "result") ? detailedRun.result : run.result;
    return merged;
  }

  function orderedBackupRuns() {
    return state.data.backupRuns.filter((run) => !state.deletedBackupRunIds || !state.deletedBackupRunIds.has(recordId(run))).map(backupRunRecord).sort((left, right) => {
      const timeDifference = new Date(pick(right, "created_at", "started_at") || 0) - new Date(pick(left, "created_at", "started_at") || 0);
      return timeDifference || recordId(right).localeCompare(recordId(left));
    });
  }

  function selectedBackupRun() {
    const runs = orderedBackupRuns();
    const routeId = backupRunRouteId();
    const requested = routeId || state.selectedBackupRunId;
    const selected = requested && runs.find((run) => recordId(run) === requested);
    if (routeId && !selected) {
      const detail = state.data.backupRunDetails[routeId];
      const detailedRun = detail && (detail.run || detail.backup_run || detail.request || (recordId(detail) === routeId ? detail : null));
      state.selectedBackupRunId = routeId;
      return detailedRun && typeof detailedRun === "object" ? detailedRun : null;
    }
    const run = selected || runs.find(backupRunActive) || runs[0] || null;
    if (run) state.selectedBackupRunId = recordId(run);
    return run;
  }

  async function loadBackupRunDetail(id, force, renderAfter) {
    if (!id || state.deletedBackupRunIds && state.deletedBackupRunIds.has(id) || state.backupRunDetailLoading.has(id) || (!force && state.data.backupRunDetails[id])) return;
    const errorKey = "backupRun:" + id;
    state.backupRunDetailLoading.add(id);
    delete state.errors[errorKey];
    try {
      const detail = await request(endpoints.backupRuns + "/" + encodeURIComponent(id));
      if (!state.deletedBackupRunIds || !state.deletedBackupRunIds.has(id)) state.data.backupRunDetails[id] = detail && typeof detail === "object" ? detail : {};
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    } finally {
      state.backupRunDetailLoading.delete(id);
    }
    if (renderAfter !== false && state.route === "jobs" && recordId(selectedBackupRun()) === id) render();
  }

  async function selectBackupRun(id) {
    if (!id) return;
    state.selectedBackupRunId = id;
    const target = "#jobs/" + encodeURIComponent(id);
    if (location.hash !== target) location.hash = target;
    else render();
    await loadBackupRunDetail(id);
  }

  function rememberBackupProfile(profile) {
    if (!profile || typeof profile !== "object" || !recordId(profile)) return;
    state.data.backupProfiles = [profile].concat(state.data.backupProfiles.filter((item) => recordId(item) !== recordId(profile)));
    state.received.add("backupProfiles");
    delete state.errors.backupProfiles;
  }

  function rememberBackupRun(run) {
    if (!run || typeof run !== "object" || !recordId(run) || state.deletedBackupRunIds && state.deletedBackupRunIds.has(recordId(run))) return;
    state.data.backupRuns = [run].concat(state.data.backupRuns.filter((item) => recordId(item) !== recordId(run)));
    state.received.add("backupRuns");
    delete state.errors.backupRuns;
  }

  function backupProfileForRun(run) {
    const id = String(pick(run, "profile_id", "backup_profile_id") || "");
    return state.data.backupProfiles.find((profile) => recordId(profile) === id) || null;
  }

  function backupProfileName(profile) {
    return String(pick(profile, "name", "profile_name") || "Unnamed snapshot backup");
  }

  function backupRunProfileName(run) {
    return String(pick(run, "profile_name", "name") || (backupProfileForRun(run) && backupProfileName(backupProfileForRun(run))) || "Backup run");
  }

  function backupRunDetail(run) {
    return run ? state.data.backupRunDetails[recordId(run)] || null : null;
  }

  function backupRunEvents(run) {
    const detail = backupRunDetail(run);
    return detail ? list(detail, "events") : [];
  }

  function backupRunArtifacts(run) {
    const detail = backupRunDetail(run);
    return detail ? list(detail, "artifacts") : [];
  }

  function backupEvidenceValue(run, ...keys) {
    const result = objectValue(run, "result");
    const resultEvidence = objectValue(result, "evidence");
    const sources = [run, result, resultEvidence];
    for (const source of sources) {
      const value = pick(source, ...keys);
      if (value !== null) return value;
    }
    const aggregateSize = keys.some((key) => ["logical_bytes", "source_bytes", "encoded_bytes", "media_bytes", "bytes_written"].includes(key));
    const perPackEvents = new Set(["pack_staged", "pack_assigned", "pack_written", "spool_reclaimed"]);
    for (const event of backupRunEvents(run).slice().reverse()) {
      if (aggregateSize && perPackEvents.has(String(pick(event, "event_type") || "").toLowerCase())) continue;
      const value = pick(objectValue(event, "evidence"), ...keys);
      if (value !== null) return value;
    }
    for (const artifact of backupRunArtifacts(run).slice().reverse()) {
      const value = pick(objectValue(artifact, "metadata"), ...keys) || pick(artifact, ...keys);
      if (value !== null) return value;
    }
    return null;
  }

  function backupLiveIo(run) {
    return objectValue(objectValue(run, "result"), "live_io");
  }

  function backupPreparationProgress(run) {
    return objectValue(objectValue(run, "result"), "preparation_progress");
  }

  function backupTransferPhase(value) {
    const phase = String(value || "").toLowerCase();
    if (["backup_write", "tape_write", "writing", "spooling"].includes(phase)) return "backup_write";
    if (["full_readback", "tape_read", "tape_readback", "verifying", "reading"].includes(phase)) return "full_readback";
    if (["source_stability_check", "final_source_check"].includes(phase)) return "source_stability_check";
    if (["source_inventory", "inventory", "inventorying"].includes(phase)) return "source_inventory";
    return phase;
  }

  function backupExpectedTransferPhase(run) {
    const preparationStage = backupTransferPhase(pick(backupPreparationProgress(run), "stage"));
    if (preparationStage) return preparationStage;
    const mediaPhase = backupTransferPhase(backupMediaRequestPhase(run));
    if (backupRunState(run) === "waiting_for_media" && mediaPhase) return mediaPhase;
    const runState = backupRunState(run);
    if (["writing", "waiting_for_next_media", "next_media", "media_required", "written", "finalizing"].includes(runState)) return "backup_write";
    if (runState === "verifying") return "full_readback";
    if (runState === "inventorying") return "source_inventory";
    const retained = objectValue(objectValue(run, "result"), "transfer_progress");
    return backupTransferPhase(pick(retained, "phase"));
  }

  function backupTransferProgress(run, nowMilliseconds) {
    const result = objectValue(run, "result");
    const liveIo = objectValue(result, "live_io");
    const retained = objectValue(result, "transfer_progress");
    const preparation = backupPreparationProgress(run);
    const phase = backupExpectedTransferPhase(run);
    const waiting = backupRunState(run) === "waiting_for_media" || backupNeedsNextMedia(run);
    const sampleMatches = (sample) => {
      const samplePhase = backupTransferPhase(pick(sample, "phase", "stage"));
      return Boolean(samplePhase) && (!phase || samplePhase === phase);
    };
    const liveMatches = sampleMatches(liveIo);
    const retainedMatches = sampleMatches(retained);
    const liveTimestamp = Date.parse(String(pick(liveIo, "sampled_at") || ""));
    const liveFresh = !waiting && liveMatches && Number.isFinite(liveTimestamp) && !backupLiveIoStale(liveIo, nowMilliseconds);
    let sample = liveFresh ? liveIo : retainedMatches ? retained : liveMatches ? liveIo : {};
    if (["source_inventory", "source_stability_check"].includes(phase) && sampleMatches(preparation)) sample = preparation;

    const numeric = (source, ...keys) => {
      const value = pick(source, ...keys);
      if (value === null || value === undefined || value === "") return null;
      const number = Number(value);
      return Number.isFinite(number) && number >= 0 ? number : null;
    };
    const firstNumber = (...values) => values.find((value) => value !== null && value !== undefined) ?? null;
    const manifestBytes = numeric({ value: backupEvidenceValue(run, "logical_bytes", "source_bytes") }, "value");
    const manifestFiles = numeric({ value: backupEvidenceValue(run, "file_count", "source_file_count") }, "value");
    const preparationPhase = phase === "source_inventory" || phase === "source_stability_check";
    const processedBytes = preparationPhase
      ? numeric(sample, "bytes_hashed")
      : numeric(sample, "pipeline_bytes_processed", "logical_bytes_processed");
    const processedFiles = phase === "source_inventory" || phase === "source_stability_check"
      ? numeric(sample, "files_hashed")
      : numeric(sample, "files_processed");
    const progressBasis = phase === "source_stability_check" ? "sha256_source_bytes_over_manifest_logical_bytes" : String(pick(sample, "progress_basis") || "");
    const totalBytes = phase === "source_stability_check" ? manifestBytes
      : progressBasis === "native_archive_bytes_over_staged_bytes" ? firstNumber(
        numeric(sample, "pipeline_bytes_total"),
        numeric(retained, "pipeline_bytes_total"),
        numeric(liveIo, "pipeline_bytes_total")
      ) : null;
    const totalFiles = phase === "source_inventory" ? null : firstNumber(
      numeric(sample, "files_total"),
      numeric(retained, "files_total"),
      numeric(liveIo, "files_total"),
      phase === "source_stability_check" ? manifestFiles : null
    );
    const percentBasis = phase === "source_stability_check"
      ? "bytes"
      : progressBasis === "native_archive_bytes_over_staged_bytes" ? "bytes"
      : BACKUP_RECORD_PROGRESS_BASES.has(progressBasis) ? "records" : null;
    const rawPercent = percentBasis === "records" && processedFiles !== null && totalFiles !== null
      ? totalFiles === 0 && processedFiles === 0 ? 100 : totalFiles > 0 ? Math.min(100, Math.max(0, processedFiles / totalFiles * 100)) : null
      : percentBasis === "bytes" && processedBytes !== null && totalBytes !== null
        ? totalBytes === 0 && processedBytes === 0 ? 100 : totalBytes > 0 ? Math.min(100, Math.max(0, processedBytes / totalBytes * 100)) : null
        : null;
    const percent = rawPercent === null ? null : backupRunActive(run) ? Math.min(99, rawPercent) : rawPercent;
    const sampleTimestamp = Date.parse(String(pick(sample, "sampled_at") || ""));
    const sampleFresh = phase === "source_inventory" || phase === "source_stability_check"
      ? !waiting && Number.isFinite(sampleTimestamp) && !backupLiveIoStale(sample, nowMilliseconds)
      : liveFresh;
    const stale = !waiting && Number.isFinite(sampleTimestamp) && backupLiveIoStale(sample, nowMilliseconds);
    const rate = sampleFresh
      ? phase === "source_inventory" || phase === "source_stability_check"
        ? numeric(sample, "hash_bytes_per_second")
        : numeric(liveIo, "pipeline_bytes_per_second")
      : null;
    const entryRate = sampleFresh && percentBasis === "records" ? numeric(liveIo, "archive_entries_per_second") : null;
    const etaSeconds = percentBasis === "bytes" && rate !== null && rate > 0 && processedBytes !== null && totalBytes !== null && totalBytes > processedBytes
      ? (totalBytes - processedBytes) / rate
      : null;
    return {
      phase,
      processedBytes,
      totalBytes,
      processedFiles,
      totalFiles,
      percent,
      rawPercent,
      percentBasis,
      progressBasis,
      pipelineBasis: String(pick(sample, "pipeline_basis") || ""),
      phaseComplete: rawPercent === 100,
      sampleFresh,
      stale,
      paused: waiting,
      rate,
      entryRate,
      etaSeconds,
      sampledAt: pick(sample, "sampled_at"),
      sample,
      liveIo: liveFresh ? liveIo : {},
      preparation
    };
  }

  function backupLiveIoStale(liveIo, nowMilliseconds) {
    const sampledAt = Date.parse(String(pick(liveIo, "sampled_at") || ""));
    if (!Number.isFinite(sampledAt)) return false;
    const sampleWindow = Number(pick(liveIo, "sample_window_ms"));
    const reportedStaleAfterSeconds = Number(pick(liveIo, "stale_after_seconds"));
    const staleAfter = Number.isFinite(reportedStaleAfterSeconds) && reportedStaleAfterSeconds >= 5 && reportedStaleAfterSeconds <= 300
      ? reportedStaleAfterSeconds * 1000
      : Math.max(12000, Number.isFinite(sampleWindow) && sampleWindow > 0 ? sampleWindow * 3 : 0);
    const now = Number.isFinite(nowMilliseconds) ? nowMilliseconds : Date.now();
    return sampledAt > now + 5000 || now - sampledAt > staleAfter;
  }

  function backupDurationLabel(milliseconds) {
    const value = Number(milliseconds);
    if (!Number.isFinite(value) || value < 0) return "Unavailable";
    const seconds = Math.floor(value / 1000);
    const hours = Math.floor(seconds / 3600);
    const minutes = Math.floor((seconds % 3600) / 60);
    const remainder = seconds % 60;
    if (hours) return hours + "h " + minutes + "m";
    if (minutes) return minutes + "m " + remainder + "s";
    return remainder + "s";
  }

  function backupLiveActivity(liveIo, livePhase) {
    const aliases = {
      filling_disk_buffer: "buffering",
      spooling: "buffering",
      refilling: "buffering",
      refilling_spool: "buffering",
      despooling_to_tape: "despooling",
      reclaiming_spool: "despooling",
      no_data_movement: "idle",
      waiting_for_resource: "waiting"
    };
    const reported = String(pick(liveIo, "activity") || "").toLowerCase();
    const normalized = aliases[reported] || reported;
    if (["starting", "buffering", "streaming", "despooling", "idle", "stalled", "waiting", "reading", "restoring"].includes(normalized)) return normalized;
    const numeric = (key) => {
      const value = pick(liveIo, key);
      return value === null || value === undefined || value === "" ? Number.NaN : Number(value);
    };
    if (numeric("tape_write_bytes_per_second") > 0) return "streaming";
    if (numeric("tape_read_bytes_per_second") > 0) return livePhase === "restore" ? "restoring" : "reading";
    if (numeric("spool_drain_bytes_per_second") > 0) return "despooling";
    if (numeric("spool_fill_bytes_per_second") > 0) return "buffering";
    const measuredRates = [
      numeric("pipeline_bytes_per_second"),
      numeric("tape_write_bytes_per_second"),
      numeric("tape_read_bytes_per_second"),
      numeric("spool_fill_bytes_per_second"),
      numeric("spool_drain_bytes_per_second")
    ].filter(Number.isFinite);
    if (Number(pick(liveIo, "sample_window_ms")) > 0 && measuredRates.length && measuredRates.every((value) => value === 0)) return "idle";
    return "starting";
  }

  function backupNativeEngineState(liveIo) {
    return String(pick(liveIo, "engine_state") || "").toLowerCase();
  }

  function backupLiveActivityLabel(activity, livePhase, directDelivery, engineState) {
    const nativeLabels = {
      packing: "Packing the archive buffer",
      packing_pack: "Packing the next archive pack",
      refilling_spool: "Refilling the archive buffer",
      validating: "Validating the archive buffer",
      validating_pack: "Validating the next archive pack",
      hashing_pack: "Hashing the completed archive pack",
      writing_native_volume: "Streaming a native volume to tape",
      writing_native_pack: "Streaming an archive pack to tape",
      reading_native_volume: "Reading the volume back now",
      reading_native_pack: "Reading the written pack back"
    };
    if (nativeLabels[engineState]) return nativeLabels[engineState];
    const labels = {
      starting: "Starting the data pipeline",
      buffering: directDelivery ? "Starting the tape stream" : "Filling the bounded archive buffer",
      streaming: directDelivery ? "Streaming directly to tape" : "Writing verified archive packs to tape",
      despooling: directDelivery ? "Streaming directly to tape" : "Writing verified archive packs to tape",
      idle: "No data movement",
      stalled: "Transfer stalled",
      waiting: "Waiting for the archive engine",
      reading: "Reading tape",
      restoring: "Writing restored data to disk"
    };
    return labels[activity] || backupLivePhaseLabel(livePhase);
  }

  function backupLivePhaseLabel(value) {
    const labels = {
      inventory: "Scanning source storage",
      inventorying: "Scanning source storage",
      source_inventory: "Scanning source storage",
      spooling: "Buffering on disk",
      backup_write: "Backup data pipeline",
      tape_write: "Backup data pipeline",
      writing: "Backup data pipeline",
      tape_read: "Reading tape",
      tape_readback: "Reading tape for verification",
      full_readback: "Reading tape for verification",
      verifying: "Reading tape for verification",
      restore: "Writing restored data to disk"
    };
    const phase = String(value || "measuring").toLowerCase();
    return labels[phase] || human(phase);
  }

  function renderBackupPreparationProgress(run) {
    if (BACKUP_TERMINAL_STATES.has(backupRunState(run))) return "";
    const runState = backupRunState(run);
    const progress = backupPreparationProgress(run);
    const stage = String(pick(progress, "stage") || "");
    const isPreparationState = ["preparing", "inventorying"].includes(runState);
    if (!isPreparationState && !stage) return "";

    const sampledAt = pick(progress, "sampled_at");
    const sampledMilliseconds = sampledAt ? Date.parse(String(sampledAt)) : Number.NaN;
    if (!stage || !Number.isFinite(sampledMilliseconds)) {
      const preflight = runState === "preparing";
      const heading = preflight ? "Validating backup inputs" : "Starting source inventory";
      const detail = preflight
        ? "Checking the immutable snapshot, native catalog, drive, tape, and bounded-spool watermarks before the source scan begins. Tape writing has not started."
        : "Waiting for the worker's first source-scan sample. Tape writing has not started.";
      return '<section class="backup-live-io backup-preparation measuring" role="status"><div class="backup-live-io-head"><div><span>Backup preparation</span><h3>' + esc(heading) + '</h3></div><strong>' + (preflight ? "Preflight" : "Starting…") + '</strong></div><p>' + esc(detail) + "</p></section>";
    }

    const stale = backupLiveIoStale(progress);
    const step = String(pick(progress, "step") || "discovering_and_hashing");
    const stepLabels = {
      discovering_and_hashing: stage === "source_stability_check" ? "Re-reading and hashing the source" : "Scanning and hashing the source",
      sorting: "Sorting manifest entries",
      writing_manifest: "Writing the recovery manifest",
      digesting_manifest: "Sealing the recovery manifest"
    };
    const heading = stepLabels[step] || human(step);
    const numeric = (key) => {
      const value = pick(progress, key);
      return value === null || value === undefined || value === "" ? Number.NaN : Number(value);
    };
    const readBytes = numeric("bytes_hashed");
    const discoveredBytes = numeric("logical_bytes_discovered");
    const filesHashed = numeric("files_hashed");
    const filesDiscovered = numeric("files_discovered");
    const entriesDiscovered = numeric("entries_discovered");
    const elapsedMilliseconds = numeric("elapsed_ms");
    const rate = numeric("hash_bytes_per_second");
    const count = (value) => Number.isFinite(value) && value >= 0 ? Math.trunc(value).toLocaleString() : "Unavailable";
    const amount = (value) => Number.isFinite(value) && value >= 0 ? bytes(value) : "Unavailable";
    const elapsed = (() => {
      if (!Number.isFinite(elapsedMilliseconds) || elapsedMilliseconds < 0) return "Unavailable";
      const seconds = Math.floor(elapsedMilliseconds / 1000);
      const hours = Math.floor(seconds / 3600);
      const minutes = Math.floor((seconds % 3600) / 60);
      const remainder = seconds % 60;
      if (hours) return hours + "h " + minutes + "m";
      if (minutes) return minutes + "m " + remainder + "s";
      return remainder + "s";
    })();
    const rateLabel = stale
      ? "Rate hidden until next update"
      : step === "sorting"
        ? "Hashing paused for manifest sort"
        : step !== "discovering_and_hashing"
        ? "Hash pass complete"
        : Number.isFinite(rate) && rate >= 0 ? bytes(rate) + "/s" : "Measuring rate…";
    const footer = stage === "source_stability_check"
      ? "Tape readback is complete. TapeScale is confirming that the immutable source stayed unchanged before it commits the recovery point."
      : "Tape writing has not started. The final source total is discovered while the tree is walked, so no completion percentage is estimated.";
    return '<section class="backup-live-io backup-preparation' + (stale ? " stale" : "") + '" role="status"><div class="backup-live-io-head"><div><span>' + (stage === "source_stability_check" ? "Final source check" : "Source inventory") + '</span><h3>' + esc(heading) + '</h3></div><strong>' + (stale ? "Update delayed" : "Updated " + esc(date(sampledAt))) + '</strong></div><div class="backup-live-rate-grid backup-preparation-grid"><div><span>SHA-256 bytes read</span><strong>' + esc(amount(readBytes)) + '</strong><small>' + esc(rateLabel) + '</small></div><div><span>Files hashed</span><strong>' + esc(count(filesHashed)) + '</strong><small>' + esc(count(filesDiscovered)) + ' discovered</small></div><div><span>Source bytes found</span><strong>' + esc(amount(discoveredBytes)) + '</strong><small>Growing total</small></div><div><span>Elapsed</span><strong>' + esc(elapsed) + '</strong><small>' + esc(count(entriesDiscovered)) + ' entries found</small></div></div><p>' + esc(footer) + "</p></section>";
  }

  function renderBackupLiveThroughput(run) {
    if (BACKUP_TERMINAL_STATES.has(backupRunState(run))) return "";
    const runState = backupRunState(run);
    const preparationStage = backupTransferPhase(pick(backupPreparationProgress(run), "stage"));
    if (["preparing", "inventorying"].includes(runState) || preparationStage === "source_stability_check") return "";
    const waiting = ["waiting_for_media", "waiting_for_next_media", "next_media", "media_required"].includes(runState);
    if (waiting) {
      return '<section class="backup-live-io waiting" role="status"><div class="backup-live-io-head"><div><span>Live transfer</span><h3>Waiting for tape</h3></div><strong>Paused</strong></div><p>No disk or tape transfer is active while the job waits for the required cartridge.</p></section>';
    }

    const liveIo = backupLiveIo(run);
    const sampledAt = liveIo && pick(liveIo, "sampled_at");
    const sampledMilliseconds = sampledAt ? Date.parse(String(sampledAt)) : Number.NaN;
    const stale = liveIo && Number.isFinite(sampledMilliseconds) && backupLiveIoStale(liveIo);
    if (!liveIo || !Number.isFinite(sampledMilliseconds) || stale) {
      const heading = stale ? "Transfer sample is stale" : "Measuring transfer speed";
      const detail = stale
        ? "The last worker sample is no longer current. Rates are hidden until a fresh measurement arrives. Last sample: " + date(sampledAt) + "."
        : "Waiting for the worker's first timestamped measurement. No rate is estimated from elapsed time or total bytes.";
      return '<section class="backup-live-io ' + (stale ? "stale" : "measuring") + '" role="status"><div class="backup-live-io-head"><div><span>Live transfer</span><h3>' + esc(heading) + '</h3></div><strong>' + (stale ? "Update delayed" : "Measuring…") + '</strong></div><p>' + esc(detail) + "</p></section>";
    }

    const sampleWindow = Number(pick(liveIo, "sample_window_ms"));
    const windowLabel = Number.isFinite(sampleWindow) && sampleWindow > 0 ? "Rolling " + (sampleWindow / 1000).toFixed(sampleWindow % 1000 === 0 ? 0 : 1) + " second sample" : "Current worker sample";
    const tapeCountersAvailable = pick(liveIo, "tape_counters_available");
    const tapeReadCounterAvailable = pick(liveIo, "tape_read_counter_available");
    const tapeWriteCounterAvailable = pick(liveIo, "tape_write_counter_available");
    const tapeReadAvailable = tapeReadCounterAvailable == null ? tapeCountersAvailable : tapeReadCounterAvailable;
    const tapeWriteAvailable = tapeWriteCounterAvailable == null ? tapeCountersAvailable : tapeWriteCounterAvailable;
    const pipelineBasis = pick(liveIo, "pipeline_basis");
    const tapeBasis = pick(liveIo, "tape_basis", "tape_counters_basis", "basis");
    const spoolBasis = pick(liveIo, "spool_basis");
    const livePhase = String(pick(liveIo, "phase") || runState).toLowerCase();
    const engineState = backupNativeEngineState(liveIo);
    const directDelivery = backupDataDelivery(run) === "direct";
    let activity = backupLiveActivity(liveIo, livePhase);
    const nativePacking = ["packing", "packing_pack", "refilling_spool"].includes(engineState);
    const nativeValidating = ["validating", "validating_pack", "hashing_pack"].includes(engineState);
    const nativeWriting = ["writing_native_volume", "writing_native_pack"].includes(engineState);
    const nativeReadback = ["reading_native_volume", "reading_native_pack"].includes(engineState);
    if ((nativePacking || nativeValidating) && activity === "idle") activity = "buffering";
    const backupPipeline = !nativeReadback && ["backup_write", "tape_write", "writing", "spooling"].includes(livePhase);
    const readPipeline = nativeReadback || ["full_readback", "tape_read", "tape_readback", "verifying", "restore"].includes(livePhase);
    const pipelineLabel = nativePacking
      ? "DAR pack production"
      : engineState === "hashing_pack"
        ? "Archive-pack SHA-256"
        : nativeValidating
          ? "Archive-pack validation"
          : nativeWriting
            ? "Native pack stream"
            : nativeReadback
              ? "Physical readback"
              : backupPipeline ? "Archive write stream" : readPipeline ? "Archive read stream" : "Archive engine stream";
    const pipelineDetail = nativePacking
      ? "Source files packaged into a bounded rolling disk buffer · tape stays safely parked during pack production"
      : engineState === "hashing_pack"
        ? "The completed disk pack is hashed before it joins the tape-ready queue"
        : nativeValidating
          ? "A completed archive pack is checked before it joins the tape-ready queue"
          : nativeWriting
            ? "Completed TapeScale Native pack bytes"
            : nativeReadback
              ? "Immediate readback of the just-written physical volume"
              : "Engine stream bytes · not source logical bytes";
    const rate = (value, available) => {
      if (available === false) return "Unavailable";
      if (value === null || value === undefined || value === "") return "Measuring…";
      const numeric = Number(value);
      return Number.isFinite(numeric) && numeric >= 0 ? bytes(numeric) + "/s" : "Unavailable";
    };
    const pipelineRate = pick(liveIo, "pipeline_bytes_per_second");
    const tapeWriteRate = pick(liveIo, "tape_write_bytes_per_second");
    const tapeReadRate = pick(liveIo, "tape_read_bytes_per_second");
    const spoolBytesValue = pick(liveIo, "spool_bytes");
    const spoolCapacityValue = pick(liveIo, "spool_capacity_bytes");
    const batchTarget = Number(pick(liveIo, "spool_target_bytes")) > 0 && Number(pick(liveIo, "spool_high_water_bytes")) > 0;
    const spoolTargetValue = pick(liveIo, "spool_target_bytes", "spool_high_water_bytes");
    const spoolLowWaterValue = pick(liveIo, "spool_low_water_bytes");
    const spoolReclaimedValue = pick(liveIo, "spool_reclaimed_bytes");
    const spoolPackCountValue = pick(liveIo, "spool_pack_count");
    const spoolFileCountValue = pick(liveIo, "spool_file_count");
    const spoolFilesValue = spoolPackCountValue ?? spoolFileCountValue;
    const spoolFillRate = pick(liveIo, "spool_fill_bytes_per_second");
    const spoolDrainRate = pick(liveIo, "spool_drain_bytes_per_second");
    const spoolBytes = spoolBytesValue === null ? Number.NaN : Number(spoolBytesValue);
    const spoolCapacity = batchTarget ? Number(pick(liveIo, "spool_high_water_bytes")) : spoolCapacityValue === null ? Number.NaN : Number(spoolCapacityValue);
    const spoolTarget = spoolTargetValue === null ? Number.NaN : Number(spoolTargetValue);
    const spoolLowWater = spoolLowWaterValue === null ? Number.NaN : Number(spoolLowWaterValue);
    const spoolReclaimed = spoolReclaimedValue === null ? Number.NaN : Number(spoolReclaimedValue);
    const spoolDenominator = Number.isFinite(spoolTarget) && spoolTarget > 0 ? spoolTarget : spoolCapacity;
    const targetReported = Number.isFinite(spoolTarget) && spoolTarget > 0;
    const spoolFiles = spoolFilesValue === null ? Number.NaN : Number(spoolFilesValue);
    const spoolCountLabel = spoolPackCountValue !== null ? " ready packs" : " spool files";
    const spoolMeasured = !directDelivery && (Boolean(spoolBasis) || Number.isFinite(spoolBytes) || Number.isFinite(spoolDenominator));
    const occupancy = Number.isFinite(spoolBytes) && Number.isFinite(spoolDenominator) && spoolBytes >= 0 && spoolDenominator > 0
      ? Math.min(100, spoolBytes / spoolDenominator * 100)
      : Number.NaN;
    const spoolAmount = Number.isFinite(spoolBytes) && spoolBytes >= 0
      ? bytes(spoolBytes) + (Number.isFinite(spoolDenominator) && spoolDenominator > 0 ? " / " + bytes(spoolDenominator) : "")
      : "Measuring…";
    const spoolLimit = targetReported && Number.isFinite(spoolCapacity) && spoolCapacity > 0
      ? " · hard limit " + bytes(spoolCapacity)
      : "";
    const spoolDirection = Number(spoolDrainRate) > 0 ? "Draining" : Number(spoolFillRate) > 0 ? "Filling" : "Net movement";
    const spoolRate = Number(spoolDrainRate) > 0
      ? rate(spoolDrainRate, true)
      : Number(spoolFillRate) > 0
        ? rate(spoolFillRate, true)
        : spoolFillRate != null || spoolDrainRate != null ? "0 B/s" : "Measuring…";
    const spoolCards = spoolMeasured
      ? '<div class="backup-spool-occupancy"><span>Rolling spool</span><strong>' + esc(spoolAmount) + '</strong><small>' + (Number.isFinite(occupancy) ? esc(occupancy.toFixed(1) + (batchTarget ? "% of batch target" : targetReported ? "% of high-water mark" : "% of reported spool capacity (legacy sample)")) : targetReported ? "Configured high-water mark" : "Reported spool capacity") + (Number.isFinite(spoolLowWater) && spoolLowWater >= 0 ? " · refill at/below " + esc(bytes(spoolLowWater)) : "") + esc(spoolLimit) + (Number.isFinite(spoolFiles) && spoolFiles >= 0 ? " · " + esc(Math.trunc(spoolFiles).toLocaleString()) + spoolCountLabel : "") + (Number.isFinite(spoolReclaimed) && spoolReclaimed > 0 ? " · " + esc(bytes(spoolReclaimed)) + " reclaimed" : "") + '</small></div><div><span>' + esc(spoolDirection) + '</span><strong>' + esc(spoolRate) + '</strong><small>Measured from this backup\'s bounded spool window</small></div>'
      : "";
    const idleMillisecondsValue = pick(liveIo, "progress_idle_ms");
    const timeoutMillisecondsValue = pick(liveIo, "no_progress_timeout_ms");
    const idleMilliseconds = idleMillisecondsValue === null ? Number.NaN : Number(idleMillisecondsValue);
    const timeoutMilliseconds = timeoutMillisecondsValue === null ? Number.NaN : Number(timeoutMillisecondsValue);
    const idleLabel = Number.isFinite(idleMilliseconds) && idleMilliseconds >= 0 ? backupDurationLabel(idleMilliseconds) : "an unknown interval";
    const remainingMilliseconds = Number.isFinite(idleMilliseconds) && Number.isFinite(timeoutMilliseconds)
      ? Math.max(0, timeoutMilliseconds - idleMilliseconds)
      : Number.NaN;
    const safety = Number.isFinite(remainingMilliseconds)
      ? remainingMilliseconds > 0
        ? " Automatic cancellation in " + backupDurationLabel(remainingMilliseconds) + " if every measured signal remains flat."
        : " The no-progress safety threshold has been reached."
      : "";
    const nativeActivityDetail = {
      packing: "DAR is packaging the next bounded archive pack on disk. Before startup or below low-water, tape stays safely parked until the validated reserve reaches its ready target.",
      packing_pack: "DAR is packaging the next bounded archive pack while TapeScale enforces the spool high-water mark; tape remains safely parked until the ready batch is complete.",
      refilling_spool: "TapeScale is prefilling or replenishing the validated ready reserve; tape stays at a safe tape-file boundary until the ready target or producer completion.",
      validating: "TapeScale is validating a completed archive pack before allowing it onto tape.",
      validating_pack: "TapeScale is validating a completed archive pack before allowing it onto tape.",
      hashing_pack: "TapeScale is hashing the completed disk pack before allowing it onto tape.",
      writing_native_volume: "The staged TapeScale Native volume is streaming sequentially to the physical tape.",
      writing_native_pack: "A completed archive pack is streaming sequentially to tape; its disk copy is reclaimed only after the complete tape files and filemarks close.",
      reading_native_volume: "TapeScale is immediately reading the just-written volume from physical media before it requests another tape or finalizes the backup.",
      reading_native_pack: "TapeScale is hashing the written pack from physical media after its disposable disk copy was reclaimed."
    }[engineState];
    const activityDetail = nativeActivityDetail || {
      starting: "The worker is connected and waiting for the first measured byte movement.",
      buffering: directDelivery ? "The legacy direct source-to-tape stream is starting." : "DAR is filling a bounded disk window with independently validated archive packs.",
      streaming: "The physical tape-write counter is advancing.",
      despooling: directDelivery ? "The legacy physical tape-write path is active without disk staging." : "TapeScale Native is sending the completed staged volume to tape. Physical tape rate and archive progress remain visible separately.",
      idle: "The worker is responding, but no measured " + (directDelivery ? "engine or tape" : "disk-buffer, engine, or tape") + " bytes have moved for " + idleLabel + ". This heartbeat is not counted as progress." + safety,
      stalled: "No measured " + (directDelivery ? "engine or tape" : "disk-buffer, engine, or tape") + " bytes have moved for " + idleLabel + "." + safety,
      waiting: "The archive engine is waiting for a resource; no transfer is being claimed as active." + safety,
      reading: Number(tapeReadRate) > 0 && tapeReadAvailable !== false ? "The physical tape-read counter is advancing." : "The native readback is advancing; a physical tape-read rate is not currently available.",
      restoring: "Legacy recovered data is moving through the restore stream."
    }[activity];
    const activityBadge = ({
      packing: "Packing",
      packing_pack: "Packing",
      refilling_spool: "Refilling",
      validating: "Validating",
      validating_pack: "Validating",
      hashing_pack: "Hashing",
      writing_native_volume: "Tape active",
      writing_native_pack: "Tape active",
      reading_native_volume: "Readback",
      reading_native_pack: "Readback"
    }[engineState]) || ({
      starting: "Starting…",
      buffering: "Buffering",
      streaming: "Tape active",
      despooling: "Tape handoff",
      idle: "No movement",
      stalled: "Action required",
      waiting: "Engine wait",
      reading: "Tape active",
      restoring: "Restoring"
    }[activity] || "Updated");
    const basis = [
      pipelineBasis ? "Engine progress: " + human(pipelineBasis) : null,
      !directDelivery && spoolBasis ? "Rolling spool: " + human(spoolBasis) : null,
      tapeBasis ? "Physical tape I/O: " + human(tapeBasis) : tapeCountersAvailable === false ? "Physical tape counters unavailable on this host or drive" : "Physical tape counters measuring",
      engineState ? "Native engine: " + human(engineState) : null
    ].filter(Boolean).join(" · ");
    const tapeRateCard = nativePacking || nativeValidating
      ? '<div><span>Tape</span><strong>Idle</strong><small>Preparing the next verified pack</small></div>'
      : readPipeline
      ? '<div><span>Tape read</span><strong>' + esc(rate(tapeReadRate, tapeReadAvailable)) + "</strong></div>"
      : backupPipeline
        ? '<div><span>Tape write</span><strong>' + esc(rate(tapeWriteRate, tapeWriteAvailable)) + "</strong></div>"
        : "";
    return '<section class="backup-live-io activity-' + esc(activity) + '" role="status"><div class="backup-live-io-head"><div><span>Live transfer</span><h3>' + esc(backupLiveActivityLabel(activity, livePhase, directDelivery, engineState)) + '</h3></div><strong>' + esc(activityBadge) + ' · ' + esc(date(sampledAt)) + '</strong></div><div class="backup-live-rate-grid backup-transfer-grid">' + spoolCards + '<div><span>' + esc(pipelineLabel) + '</span><strong>' + esc(rate(pipelineRate, true)) + '</strong><small>' + esc(pipelineDetail) + "</small></div>" + tapeRateCard + '</div><p class="backup-live-activity-detail">' + esc(activityDetail || "The worker is reporting a current transfer sample.") + '</p><p>' + esc(windowLabel + (basis ? " · " + basis : "")) + "</p></section>";
  }

  function backupApproximateDuration(seconds) {
    const value = Number(seconds);
    if (!Number.isFinite(value) || value < 0) return null;
    if (value < 60) return "less than 1 min";
    const minutes = value / 60;
    if (minutes < 10) return Math.max(1, Math.round(minutes)) + " min";
    if (minutes < 120) return Math.max(5, Math.round(minutes / 5) * 5) + " min";
    if (minutes < 1440) {
      const rounded = Math.max(2, Math.round(minutes / 15) * 15);
      const hours = Math.floor(rounded / 60);
      const remainder = rounded % 60;
      return hours + "h" + (remainder ? " " + remainder + "m" : "");
    }
    return Math.max(1, Math.round(minutes / 60)) + "h";
  }

  function backupMediaWriteStarted(run) {
    const boundary = backupEvidenceValue(run, "media_write_started");
    if (boundary === true || String(boundary).toLowerCase() === "true") return true;
    if (boundary === false || String(boundary).toLowerCase() === "false") return false;
    return null;
  }

  function backupTerminalBeforeMediaWrite(run) {
    return BACKUP_TERMINAL_STATES.has(backupRunState(run)) && backupMediaWriteStarted(run) === false;
  }

  function backupPercentLabel(value) {
    const percent = Number(value);
    if (!Number.isFinite(percent)) return null;
    if (percent > 0 && percent < 1) return "<1%";
    return (percent < 10 && percent % 1 ? percent.toFixed(1) : Math.round(percent).toString()) + "%";
  }

  function backupCurrentTapeLabel(run) {
    const request = objectValue(run, "media_request");
    const rawSequence = pick(request, "volume_order", "volume_sequence", "media_sequence");
    const sequence = rawSequence === null || rawSequence === undefined || rawSequence === "" ? Number.NaN : Number(rawSequence);
    const volumes = backupRunVolumes(run);
    const requested = Number.isInteger(sequence) ? volumes.find((volume) => volume.sequence === sequence) : null;
    return String(
      pick(request, "expected_cartridge_label", "cartridge_label")
      || (requested && requested.label)
      || pick(run, "expected_cartridge_label", "cartridge_label")
      || (volumes.length ? volumes[volumes.length - 1].label : "")
      || (Number.isInteger(sequence) ? "Tape " + sequence : "Not assigned")
    );
  }

  function backupOperatorAction(run) {
    const waiting = backupRunState(run) === "waiting_for_media" || backupNeedsNextMedia(run);
    const requestState = backupMediaRequestState(run);
    if (!waiting || ["authorized", "loaded"].includes(requestState)) return null;
    const readback = backupMediaIsReadback(run);
    const next = backupNeedsNextMedia(run);
    const sequence = backupNextVolumeSequence(run);
    const allowed = objectValue(run, "allowed_actions");
    const canAssign = pick(allowed, readback ? "assign_media" : next ? "assign_next_media" : "assign_media") === true;
    return {
      heading: readback ? "Load tape " + sequence + " for readback" : next ? "Load tape " + sequence + " to continue" : "Choose the first tape",
      detail: readback
        ? "Unload and remove the current tape, then insert the exact recorded archive tape requested for readback. TapeScale will not erase or relabel it."
        : next
          ? "The previous archive tape is full. Unload and remove it, then insert a different prepared scratch tape to continue the same backup."
          : "Confirm the loaded prepared scratch tape and authorize its overwrite. Nothing has been written yet.",
      button: canAssign
        ? '<button class="button button-primary" type="button" data-action="assign-backup-media" data-id="' + esc(recordId(run)) + '">' + (readback ? "Load tape for readback" : next ? "Load next tape" : "Continue with tape") + "</button>"
        : ""
    };
  }

  function backupCurrentOperation(run, nowMilliseconds) {
    const runState = backupRunState(run);
    const progress = backupTransferProgress(run, nowMilliseconds);
    const preparation = progress.preparation;
    const successful = ["verified", "passed", "completed", "complete"].includes(runState);
    const terminal = BACKUP_TERMINAL_STATES.has(runState);
    const prewriteTerminal = backupTerminalBeforeMediaWrite(run);
    const stagedDiskPackWork = prewriteTerminal && progress.pipelineBasis === "native_v2_pack_bytes";
    const cancellationRequested = Boolean(pick(run, "cancel_requested_at"));
    const waiting = progress.paused;
    const mediaAccepted = waiting && ["authorized", "loaded"].includes(backupMediaRequestState(run));
    const direct = backupDataDelivery(run) === "direct";
    const liveIo = progress.liveIo;
    const durationCounter = (...keys) => {
      const value = pick(liveIo, ...keys);
      if (value === null || value === undefined || value === "") return Number.NaN;
      const numeric = Number(value);
      return Number.isFinite(numeric) && numeric >= 0 ? numeric : Number.NaN;
    };
    const livePhase = backupTransferPhase(pick(liveIo, "phase"));
    const engineState = backupNativeEngineState(liveIo);
    const nativePacking = ["packing", "packing_pack", "refilling_spool"].includes(engineState);
    const nativeValidating = ["validating", "validating_pack", "hashing_pack"].includes(engineState);
    const nativeWriting = ["writing_native_volume", "writing_native_pack"].includes(engineState);
    const nativeReadback = ["reading_native_volume", "reading_native_pack"].includes(engineState);
    let activity = progress.sampleFresh && livePhase ? backupLiveActivity(liveIo, livePhase) : null;
    if ((nativePacking || nativeValidating) && activity === "idle") activity = "buffering";
    const preparationStep = String(pick(preparation, "step") || "");
    const step = Math.max(0, backupPhaseIndex(run));
    let heading = backupRunStateLabel(run);
    let badge = progress.stale ? "Update delayed" : waiting ? "Paused" : "In progress";
    let detail = "TapeScale is advancing this backup and retaining durable evidence.";

    if (successful) {
      heading = "Backup verified";
      badge = "Protected";
      detail = "The complete archive was written, read back, and retained as a recovery point.";
    } else if (terminal) {
      badge = backupRunStateLabel(run);
      if (progress.processedBytes === null && progress.processedFiles === null) {
        heading = backupRunStateLabel(run);
        detail = "No transfer progress was recorded before this attempt stopped.";
      } else if (stagedDiskPackWork) {
        heading = "Last confirmed disk-pack work";
        detail = "This is temporary pack production retained before the backup stopped. The selected tape is untouched, and restarting rebuilds staging from the saved snapshot.";
      } else {
        heading = "Last confirmed progress";
        detail = "This is the last cumulative position retained before the backup stopped.";
      }
    } else if (mediaAccepted) {
      heading = backupMediaRequestState(run) === "loaded" ? "Tape loaded; resuming" : "Tape accepted; resuming";
      badge = "Starting";
      detail = "This tape handoff is complete. The worker is rechecking the drive and may request another archive tape later if the job requires one.";
    } else if (waiting) {
      const action = backupOperatorAction(run);
      heading = action ? action.heading : "Waiting for tape";
      detail = progress.processedBytes === null && progress.processedFiles === null ? "No transfer is active until the requested tape is confirmed." : "Transfer is paused at the last confirmed position until the requested tape is confirmed.";
    } else if (progress.phase === "source_stability_check") {
      heading = "Confirming source snapshot";
      badge = progress.stale ? "Update delayed" : "Checking";
      detail = "Tape readback is complete. TapeScale is hashing the source again before it seals the recovery point.";
    } else if (runState === "preparing") {
      heading = "Validating backup inputs";
      badge = "Preflight";
      detail = "Checking the snapshot, native catalog, drive, tape, and bounded-spool watermarks before source inventory begins.";
    } else if (runState === "inventorying" || progress.phase === "source_inventory") {
      const postScan = {
        sorting: ["Sorting manifest entries", "Organizing", "The source scan and hash pass are complete. TapeScale is ordering the fixed entry set without rereading file data."],
        writing_manifest: ["Writing the recovery manifest", "Recording", "The source scan is complete. TapeScale is writing the fixed recovery manifest that will drive later browsing and comparison."],
        digesting_manifest: ["Sealing the recovery manifest", "Sealing", "The source scan is complete. TapeScale is computing the final content address for the fixed recovery manifest."]
      }[preparationStep];
      heading = postScan ? postScan[0] : "Scanning and hashing source";
      badge = progress.stale ? "Update delayed" : postScan ? postScan[1] : progress.sampledAt ? "Scanning" : "Starting";
      detail = postScan ? postScan[2] : "The source total grows while the tree is walked, so TapeScale does not guess a completion percentage.";
    } else if (runState === "writing") {
      const nativeStages = {
        packing: ["Packing the rolling archive buffer", "Packing", "DAR is packaging the next bounded archive pack. Tape remains at a safe boundary until the validated startup or refill reserve is ready."],
        packing_pack: ["Packing the next archive pack", "Packing", "DAR is building an independently finalized pack while tape remains safely parked at a complete filemark."],
        refilling_spool: ["Refilling the archive buffer", "Refilling", "TapeScale is prefilling or replenishing the validated reserve; tape remains at a safe tape-file boundary until the ready target or producer completion."],
        validating: ["Validating an archive pack", "Validating", "TapeScale is checking a completed DAR pack before allowing it onto tape."],
        validating_pack: ["Validating the next archive pack", "Validating", "TapeScale is checking a completed DAR pack before allowing it onto tape."],
        hashing_pack: ["Hashing the completed archive pack", "Hashing", "TapeScale is computing and retaining the completed disk pack's SHA-256 before allowing it onto tape."],
        writing_native_volume: ["Streaming a native volume to tape", "Tape active", "TapeScale Native v1 is writing the staged volume sequentially to the loaded cartridge."],
        writing_native_pack: ["Streaming an archive pack to tape", "Tape active", "TapeScale Native v2 is writing one completed pack and retaining its durable hash and position."],
        reading_native_volume: ["Reading the volume back now", "Verifying", "TapeScale is immediately reading the just-written physical volume before it requests another tape or finalizes the archive."],
        reading_native_pack: ["Reading the written pack back", "Verifying", "TapeScale is hashing the physical pack after its disposable spool copy was reclaimed."]
      }[engineState];
      const headings = { starting: "Starting the native archive pipeline", buffering: "Filling the rolling archive buffer", streaming: "Streaming an archive pack to tape", despooling: "Streaming an archive pack to tape", idle: "No data movement", stalled: "Transfer stalled", waiting: "Waiting for the archive engine", reading: "Reading tape back now" };
      heading = nativeStages ? nativeStages[0] : headings[activity] || (progress.sampleFresh ? "Advancing the native archive" : "Starting bounded rolling staging");
      badge = activity === "stalled" ? "Action required" : activity === "idle" ? "No movement" : activity === "waiting" ? "Waiting" : progress.stale ? "Update delayed" : progress.sampleFresh ? "Active" : "Measuring";
      if (nativeStages && activity !== "stalled" && activity !== "waiting" && !progress.stale) {
        badge = nativeStages[1];
        detail = nativeStages[2];
      } else if (progress.stale) detail = "The last cumulative position is retained. Live rates and ETA are hidden until a fresh sample arrives.";
      else if (!progress.sampleFresh) detail = "Waiting for the first live TapeScale Native sample. No transfer rate or tape movement is being claimed yet.";
      else if (activity === "waiting") detail = "The native archive engine is waiting on a resource; no source, staging, or tape movement is being claimed.";
      else if (activity === "stalled" || activity === "idle") {
        const idle = durationCounter("progress_idle_ms");
        const timeout = durationCounter("no_progress_timeout_ms");
        const safety = Number.isFinite(idle) && Number.isFinite(timeout)
          ? idle >= timeout ? " The no-progress safety threshold has been reached." : " Automatic cancellation in " + backupDurationLabel(timeout - idle) + " if every measured signal remains flat."
          : "";
        detail = "The worker is responding, but no measured source, engine, buffer, or tape bytes have moved" + (Number.isFinite(idle) ? " for " + backupDurationLabel(idle) : "") + ". The retained position will not advance until data movement resumes." + safety;
      }
      else if (direct) detail = "This legacy record used direct streaming. New TapeScale Native backups use bounded, independently validated disk packs.";
      else if (activity === "buffering") detail = "DAR is packaging small files into bounded sequential archive packs before a safe tape-file write.";
      else detail = "TapeScale Native is advancing the rolling pack set while retaining archive progress separately from physical tape rates.";
    } else if (["written", "finalizing"].includes(runState)) {
      heading = "Closing archive";
      badge = "Write complete";
      detail = "All source data was processed. TapeScale Native is closing the ordered volume set and sealing its evidence.";
    } else if (runState === "verifying") {
      heading = activity === "idle" ? "No data movement" : activity === "stalled" ? "Readback stalled" : activity === "waiting" ? "Waiting for the readback engine" : progress.sampleFresh ? "Reading archive back" : "Starting physical readback";
      badge = activity === "stalled" ? "Action required" : activity === "idle" ? "No movement" : activity === "waiting" ? "Waiting" : progress.stale ? "Update delayed" : progress.sampleFresh ? "Verifying" : "Measuring";
      if (progress.stale) detail = "The last readback position is retained. Live rates and ETA are hidden until a fresh sample arrives.";
      else if (!progress.sampleFresh) detail = "Waiting for the first live native readback sample. No tape-read movement is being claimed yet.";
      else if (activity === "waiting") detail = "TapeScale Native is waiting on a readback resource; no archive or tape-read movement is being claimed.";
      else if (activity === "idle" || activity === "stalled") {
        const idle = durationCounter("progress_idle_ms");
        const timeout = durationCounter("no_progress_timeout_ms");
        const safety = Number.isFinite(idle) && Number.isFinite(timeout)
          ? idle >= timeout ? " The no-progress safety threshold has been reached." : " Automatic cancellation in " + backupDurationLabel(timeout - idle) + " if every measured signal remains flat."
          : "";
        detail = "The worker is responding, but no measured engine or tape-read bytes have moved" + (Number.isFinite(idle) ? " for " + backupDurationLabel(idle) : "") + "." + safety;
      }
      else detail = "TapeScale Native is reading the physical archive and advancing a separate archive counter.";
    } else if (runState === "queued") {
      heading = "Waiting for a worker";
      badge = "Queued";
      detail = "Transfer has not started.";
    }

    if (cancellationRequested && !terminal) {
      heading = "Cancellation requested";
      badge = "Stopping safely";
      detail = "TapeScale has retained the request and will stop at the next safe native archive and tape boundary. Current progress remains visible while cleanup completes.";
    }

    const metrics = [];
    const number = (source, key) => {
      const value = pick(source, key);
      const numeric = Number(value);
      return value !== null && value !== undefined && value !== "" && Number.isFinite(numeric) && numeric >= 0 ? numeric : null;
    };
    if (prewriteTerminal) metrics.push({ label: "Tape written", value: "0 B", detail: "Selected tape untouched · no tape command dispatched" });
    if (progress.phase === "source_inventory") {
      const filesDiscovered = number(preparation, "files_discovered");
      const discoveredBytes = number(preparation, "logical_bytes_discovered");
      const elapsed = number(preparation, "elapsed_ms");
      metrics.push({ label: "Bytes hashed", value: progress.processedBytes === null ? "Measuring…" : bytes(progress.processedBytes), detail: progress.sampleFresh && progress.rate !== null ? bytes(progress.rate) + "/s" : progress.stale ? "Rate hidden until next update" : "Measuring rate…" });
      metrics.push({ label: "Files hashed", value: progress.processedFiles === null ? "Measuring…" : Math.trunc(progress.processedFiles).toLocaleString(), detail: filesDiscovered === null ? "Discovering files" : Math.trunc(filesDiscovered).toLocaleString() + " discovered" });
      metrics.push({ label: "Source bytes found", value: discoveredBytes === null ? "Measuring…" : bytes(discoveredBytes), detail: ["sorting", "writing_manifest", "digesting_manifest"].includes(preparationStep) ? "Final source total" : "Growing total" });
      metrics.push({ label: "Elapsed", value: elapsed === null ? "Measuring…" : backupDurationLabel(elapsed), detail: "Source inventory" });
    } else if (((progress.phase === "backup_write" && runState === "writing") || (progress.phase === "full_readback" && runState === "verifying") || progress.phase === "source_stability_check") && !terminal && !waiting) {
      const pipelineLabel = nativePacking ? "DAR archive pack" : engineState === "hashing_pack" ? "Archive-pack SHA-256" : nativeValidating ? "Archive validation" : engineState === "writing_native_volume" ? "Native volume stream" : engineState === "reading_native_volume" ? "Physical readback" : progress.phase === "backup_write" ? "Archive write stream" : progress.phase === "full_readback" ? "Archive read stream" : "Source check";
      metrics.push({ label: pipelineLabel, value: progress.sampleFresh && progress.rate !== null ? bytes(progress.rate) + "/s" : progress.stale ? "Unavailable" : "Measuring…", detail: progress.phase === "source_stability_check" ? "SHA-256 source bytes" : "Engine stream bytes · not source logical bytes" });
      if (progress.phase === "backup_write") {
        const sourceReadRate = number(liveIo, "source_read_bytes_per_second") ?? number(liveIo, "file_daemon_read_bytes_per_second");
        if (sourceReadRate !== null) metrics.push({ label: "Source read", value: bytes(sourceReadRate) + "/s", detail: engineState ? "Live DAR source-read counter" : "Legacy engine source-read counter" });
        const available = pick(liveIo, "tape_write_counter_available", "tape_counters_available");
        const tapeRate = number(liveIo, "tape_write_bytes_per_second");
        if (nativePacking || nativeValidating) metrics.push({ label: "Tape", value: "Idle", detail: "Archive is still on disk" });
        else if (engineState === "reading_native_volume") {
          const readAvailable = pick(liveIo, "tape_read_counter_available", "tape_counters_available");
          const readRate = number(liveIo, "tape_read_bytes_per_second");
          metrics.push({ label: "Tape read", value: progress.stale || readAvailable === false ? "Unavailable" : progress.sampleFresh && readRate !== null ? bytes(readRate) + "/s" : "Measuring…", detail: "Immediate physical readback" });
        } else metrics.push({ label: "Tape write", value: progress.stale || available === false ? "Unavailable" : progress.sampleFresh && tapeRate !== null ? bytes(tapeRate) + "/s" : "Measuring…", detail: "Physical drive counter" });
      } else if (progress.phase === "full_readback") {
        const available = pick(liveIo, "tape_read_counter_available", "tape_counters_available");
        const tapeRate = number(liveIo, "tape_read_bytes_per_second");
        metrics.push({ label: "Tape read", value: progress.stale || available === false ? "Unavailable" : progress.sampleFresh && tapeRate !== null ? bytes(tapeRate) + "/s" : "Measuring…", detail: "Physical drive counter" });
      }
      if (Number.isFinite(progress.entryRate) && progress.entryRate >= 0) {
        const entryRateLabel = progress.entryRate > 0 && progress.entryRate < 1
          ? "<1"
          : progress.entryRate < 10 && progress.entryRate % 1
            ? progress.entryRate.toFixed(1)
            : Math.round(progress.entryRate).toLocaleString();
        metrics.push({ label: "Archive entry rate", value: entryRateLabel + " entries/s", detail: engineState ? "Native DAR entry delta" : "Legacy engine entry delta" });
      }
      if (progress.etaSeconds !== null) {
        const eta = backupApproximateDuration(progress.etaSeconds);
        metrics.push({ label: "Estimated remaining", value: eta === "less than 1 min" ? "Less than 1 min" : "About " + eta, detail: "At the current source-hash rate" });
      }
      if (progress.phase !== "source_stability_check") metrics.push({ label: "Current tape", value: backupCurrentTapeLabel(run), detail: backupRunVolumes(run).length > 1 ? backupRunVolumes(run).length + " tapes assigned" : "Archive volume" });
    }
    if (runState === "writing" && !direct) {
      const spoolSource = progress.sampleFresh ? liveIo : progress.sample;
      const spoolBytes = number(spoolSource, "spool_bytes");
      const highWater = number(spoolSource, "spool_high_water_bytes");
      const batchTarget = highWater > 0 && number(spoolSource, "spool_target_bytes") > 0;
      const spoolCapacity = batchTarget ? highWater : number(spoolSource, "spool_capacity_bytes");
      const spoolTarget = number(spoolSource, "spool_target_bytes") ?? highWater;
      const spoolLowWater = number(spoolSource, "spool_low_water_bytes");
      const spoolReclaimed = number(spoolSource, "spool_reclaimed_bytes");
      const targetReported = spoolTarget !== null && spoolTarget > 0;
      const denominator = targetReported ? spoolTarget : spoolCapacity;
      if (spoolBytes !== null || denominator !== null) {
        const occupancy = spoolBytes !== null && denominator > 0 ? Math.min(100, spoolBytes / denominator * 100) : null;
        const lowDetail = spoolLowWater !== null ? " · refill at/below " + bytes(spoolLowWater) : "";
        const reclaimedDetail = spoolReclaimed !== null && spoolReclaimed > 0 ? " · " + bytes(spoolReclaimed) + " reclaimed" : "";
        const limitDetail = targetReported && spoolCapacity > 0 ? " · hard limit " + bytes(spoolCapacity) : "";
        metrics.push({ label: "Rolling spool", value: spoolBytes === null ? "Measuring…" : bytes(spoolBytes) + (denominator > 0 ? " / " + bytes(denominator) : ""), detail: occupancy === null ? targetReported ? "Configured high-water mark" : "Reported spool capacity" : backupPercentLabel(occupancy) + (batchTarget ? " of batch target" : targetReported ? " of high-water mark" : " of reported spool capacity (legacy sample)") + lowDetail + reclaimedDetail + limitDetail });
      }
    }

    return {
      step,
      heading,
      badge,
      detail,
      progress,
      metrics,
      action: cancellationRequested ? null : backupOperatorAction(run),
      modeNote: prewriteTerminal ? "Selected tape untouched · staging starts over on restart" : runState === "writing" ? direct ? "Legacy direct streaming record" : nativePacking || nativeValidating ? "Disk-pack production · tape safely parked" : nativeReadback ? "Physical readback after durable spool reclamation" : "TapeScale Native v2 · bounded rolling tape stream" : null,
      activity,
      preparationStep,
      cancellationRequested,
      currentFile: progress.sampleFresh ? pick(liveIo, "current_file", "current_archive_member", "current_path") : null,
      prewriteTerminal,
      stagedDiskPackWork,
      successful,
      terminal
    };
  }

  function renderBackupCurrentOperation(run) {
    const operation = backupCurrentOperation(run);
    if (operation.successful) return "";
    const progress = operation.progress;
    const progressLabel = operation.stagedDiskPackWork
      ? "Staged / hashed disk-pack work"
      : progress.phase === "full_readback"
      ? progress.percentBasis === "records" ? "Archive entries read back" : "Archive read stream position"
      : progress.phase === "source_stability_check" ? "Source snapshot checked"
        : progress.phase === "source_inventory" ? "Source inventory"
          : progress.percentBasis === "records" ? "Archive entries reached" : "Native archive stream position";
    let progressMarkup = "";
    if (progress.phase === "source_inventory") {
      const postScan = ["sorting", "writing_manifest", "digesting_manifest"].includes(operation.preparationStep);
      progressMarkup = postScan
        ? '<div class="backup-operation-position"><span>Source scan complete</span><strong>' + esc(progress.processedFiles === null ? "Complete" : Math.trunc(progress.processedFiles).toLocaleString() + " files hashed") + '</strong><small>' + esc(operation.preparationStep === "sorting" ? "Ordering the fixed manifest entry set" : operation.preparationStep === "writing_manifest" ? "Writing the fixed recovery manifest" : "Computing the manifest content address") + "</small></div>"
        : '<div class="backup-operation-progress indeterminate"><div class="progress-track" role="progressbar" aria-label="Source inventory in progress"><div class="progress-value"></div></div><div class="progress-meta"><span>Source inventory</span><span>Total grows while scanning</span></div></div>';
    } else if (progress.percentBasis === "records" && progress.processedFiles !== null && progress.totalFiles !== null && progress.totalFiles > 0 && progress.percent !== null) {
      const percent = backupPercentLabel(progress.percent);
      const displayedEntries = Math.min(progress.processedFiles, progress.totalFiles);
      const stream = operation.stagedDiskPackWork && progress.processedBytes !== null
        ? bytes(progress.processedBytes) + " staged or hashed on disk · 0 B written to tape"
        : progress.phaseComplete && !operation.terminal
        ? "All entries reached · phase finalization pending"
        : progress.processedBytes === null ? "Archive stream position unavailable" : bytes(progress.processedBytes) + " in the current archive stage";
      progressMarkup = '<div class="backup-operation-progress"><div class="progress-track" role="progressbar" aria-label="' + esc(progressLabel) + '" aria-valuemin="0" aria-valuemax="100" aria-valuenow="' + esc(progress.percent.toFixed(1)) + '"><div class="progress-value" style="width:' + esc(progress.percent.toFixed(3)) + '%"></div></div><div class="progress-meta"><strong>' + esc(progressLabel) + '</strong><strong>' + esc(percent) + '</strong><span>' + esc(Math.trunc(displayedEntries).toLocaleString()) + ' of ' + esc(Math.trunc(progress.totalFiles).toLocaleString()) + ' entries</span><span>' + esc(stream) + "</span></div></div>";
    } else if (progress.percentBasis === "records" && progress.processedFiles === 0 && progress.totalFiles === 0) {
      progressMarkup = '<div class="backup-operation-position"><span>Archive entry set</span><strong>Empty source confirmed</strong><small>' + (!operation.terminal ? "Phase finalization is still in progress" : "No archive entries were required") + "</small></div>";
    } else if (progress.percentBasis === "bytes" && progress.processedBytes === 0 && progress.totalBytes === 0) {
      progressMarkup = '<div class="backup-operation-position"><span>Source snapshot</span><strong>Empty source confirmed</strong><small>' + (!operation.terminal ? "Final evidence is still being sealed" : "No source file data required hashing") + "</small></div>";
    } else if (progress.processedBytes !== null && progress.totalBytes !== null && progress.totalBytes > 0 && progress.percent !== null) {
      const percent = backupPercentLabel(progress.percent);
      const files = progress.processedFiles !== null ? Math.trunc(progress.processedFiles).toLocaleString() + " engine entries processed" : "";
      progressMarkup = '<div class="backup-operation-progress"><div class="progress-track" role="progressbar" aria-label="' + esc(progressLabel) + '" aria-valuemin="0" aria-valuemax="100" aria-valuenow="' + esc(progress.percent.toFixed(1)) + '"><div class="progress-value" style="width:' + esc(progress.percent.toFixed(3)) + '%"></div></div><div class="progress-meta"><strong>' + esc(progressLabel) + '</strong><strong>' + esc(percent) + '</strong><span>' + esc(bytes(progress.processedBytes)) + ' of ' + esc(bytes(progress.totalBytes)) + '</span><span>' + esc(files) + "</span></div></div>";
    } else if (progress.processedBytes !== null) {
      progressMarkup = '<div class="backup-operation-position"><span>' + esc(progressLabel) + '</span><strong>' + esc(bytes(progress.processedBytes)) + '</strong><small>' + (operation.stagedDiskPackWork ? "Temporary disk-pack work · not tape bytes or archive completion" : progress.phase === "backup_write" || progress.phase === "full_readback" ? "Engine stream position · not archive completion" : progress.totalBytes === 0 ? "Manifest total is 0 B; no percentage estimated" : "Total not available; no percentage estimated") + "</small></div>";
    }
    const metrics = operation.metrics.length
      ? '<div class="backup-operation-metrics">' + operation.metrics.map((metric) => '<div><span>' + esc(metric.label) + '</span><strong>' + esc(metric.value) + '</strong>' + (metric.detail ? '<small>' + esc(metric.detail) + "</small>" : "") + "</div>").join("") + "</div>"
      : "";
    const action = operation.action
      ? '<div class="backup-operation-action"><div><strong>' + esc(operation.action.heading) + '</strong><span>' + esc(operation.action.detail) + "</span></div>" + operation.action.button + "</div>"
      : "";
    const currentFile = operation.currentFile
      ? '<div class="backup-current-file"><span>Current file</span><code title="' + esc(operation.currentFile) + '">' + esc(operation.currentFile) + '</code><small>Live DAR archive status · not retained after this phase</small></div>'
      : "";
    const sample = progress.sampledAt
      ? '<footer class="backup-operation-sample">' + (progress.paused ? "Paused at the last confirmed position" : progress.stale ? "Last sample " + esc(date(progress.sampledAt)) : "Updated " + esc(date(progress.sampledAt))) + "</footer>"
      : "";
    const classes = ["backup-current-operation", progress.paused ? "paused" : "", progress.stale ? "stale" : "", operation.cancellationRequested ? "cancellation-requested" : "", operation.activity === "stalled" ? "activity-stalled" : "", operation.activity === "idle" ? "activity-idle" : "", operation.activity === "waiting" ? "activity-waiting" : ""].filter(Boolean).join(" ");
    return '<section class="' + classes + '" aria-labelledby="backup-current-operation-title"><header><div><span>Step ' + esc(operation.step + 1) + " of " + esc(BACKUP_PHASES.length) + '</span><h2 id="backup-current-operation-title">' + esc(operation.heading) + '</h2></div><strong>' + esc(operation.badge) + '</strong></header><div class="backup-current-operation-body"><p>' + esc(operation.detail) + "</p>" + currentFile + progressMarkup + metrics + (operation.modeNote ? '<p class="backup-operation-mode">' + esc(operation.modeNote) + "</p>" : "") + action + "</div>" + sample + "</section>";
  }

  function backupPhaseIndex(run) {
    const runState = backupRunState(run);
    const phaseDefinitions = backupUsesLegacyWholeArchive(run) ? LEGACY_BACKUP_PHASES : BACKUP_PHASES;
    if (["verified", "passed", "completed", "complete"].includes(runState)) return phaseDefinitions.length - 1;
    if (backupTransferPhase(pick(backupPreparationProgress(run), "stage")) === "source_stability_check") return phaseDefinitions.findIndex((phase) => phase.aliases.includes("source_stability_check"));
    const nativeState = backupNativeEngineState(backupLiveIo(run));
    if (["packing", "packing_pack", "refilling_spool"].includes(nativeState)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("native_packing"));
    if (["validating", "validating_pack", "hashing_pack"].includes(nativeState)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("native_validating"));
    if (["writing_native_volume", "writing_native_pack"].includes(nativeState)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("native_volume_write"));
    if (["reading_native_volume", "reading_native_pack"].includes(nativeState)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("native_volume_readback"));
    if (backupMediaIsReadback(run)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("readback"));
    if (backupNeedsNextMedia(run)) return phaseDefinitions.findIndex((phase) => phase.aliases.includes("next_media"));
    const terminal = BACKUP_TERMINAL_STATES.has(runState);
    if (terminal) {
      const retained = objectValue(objectValue(run, "result"), "transfer_progress");
      const retainedPhase = backupTransferPhase(pick(retained, "phase"));
      const retainedPipelineBasis = String(pick(retained, "pipeline_basis") || "");
      const prewriteNativePacks = backupMediaWriteStarted(run) === false && retainedPipelineBasis === "native_v2_pack_bytes";
      const durableStages = [pick(retained, "last_durable_stage", "last_engine_state", "engine_state", "stage")];
      for (const event of backupRunEvents(run).slice().reverse()) {
        const evidence = objectValue(event, "evidence");
        durableStages.push(
          pick(evidence, "last_durable_stage", "last_engine_state", "engine_state", "stage", "phase", "to_state"),
          pick(event, "event_type", "to_state", "phase")
        );
      }
      for (const durableStage of durableStages) {
        const normalized = backupTransferPhase(durableStage);
        const stageIndex = phaseDefinitions.findIndex((phase) => phase.aliases.includes(normalized));
        if (stageIndex < 0) continue;
        if (prewriteNativePacks && normalized === "backup_write") continue;
        return stageIndex;
      }
      if (prewriteNativePacks && retainedPhase === "backup_write") return phaseDefinitions.findIndex((phase) => phase.aliases.includes("native_packing"));
      const retainedIndex = phaseDefinitions.findIndex((phase) => phase.aliases.includes(retainedPhase));
      if (retainedIndex >= 0) return retainedIndex;
    }
    const rawExplicit = backupEvidenceValue(run, "phase_index");
    const explicit = rawExplicit === null || rawExplicit === undefined || rawExplicit === "" ? Number.NaN : Number(rawExplicit);
    if (Number.isInteger(explicit) && explicit >= 0 && explicit < phaseDefinitions.length) return explicit;
    const evidencePhase = backupTransferPhase(backupEvidenceValue(run, "phase", "event_type") || runState);
    const fromEvidence = phaseDefinitions.findIndex((phase) => phase.aliases.includes(evidencePhase));
    if (fromEvidence >= 0) return fromEvidence;
    if (runState !== "waiting_for_media") {
      const expectedPhase = backupExpectedTransferPhase(run);
      const fromExpected = phaseDefinitions.findIndex((phase) => phase.aliases.includes(expectedPhase));
      if (fromExpected >= 0) return fromExpected;
    }
    const events = backupRunEvents(run).slice().reverse();
    for (const event of events) {
      const evidence = objectValue(event, "evidence");
      const eventName = backupTransferPhase(pick(evidence, "phase", "to_state") || pick(event, "to_state", "phase", "event_type"));
      const eventIndex = phaseDefinitions.findIndex((phase) => phase.aliases.includes(eventName));
      if (eventIndex >= 0) return eventIndex;
    }
    return 0;
  }

  function renderBackupPhaseTrack(run) {
    const current = backupPhaseIndex(run);
    const completed = ["verified", "passed", "completed", "complete"].includes(backupRunState(run));
    const failed = BACKUP_TERMINAL_STATES.has(backupRunState(run)) && !completed;
    const phaseDefinitions = backupUsesLegacyWholeArchive(run) ? LEGACY_BACKUP_PHASES : BACKUP_PHASES;
    const phases = phaseDefinitions.map((phase, index) => {
      const phaseClass = completed || index < current ? " done" : index === current ? failed ? " failed" : " current" : "";
      const marker = completed || index < current ? "✓" : index + 1;
      return '<div class="phase' + phaseClass + '"' + (index === current && !completed ? ' aria-current="step"' : "") + '><span class="phase-marker">' + esc(marker) + '</span><strong>' + esc(phase.name) + '</strong><small>' + esc(phase.detail) + "</small></div>";
    }).join("");
    const summary = "Step " + (current + 1) + " of " + phaseDefinitions.length + " · " + phaseDefinitions[current].name;
    return '<div class="phase-track backup-phase-track backup-phase-desktop" aria-label="Backup phases">' + phases + '</div><details class="backup-phase-mobile"><summary><span>Backup journey</span><strong>' + esc(summary) + '</strong></summary><div class="phase-track backup-phase-track" aria-label="All backup phases">' + phases + "</div></details>";
  }

  function backupTableProgressLabel(run) {
    if (BACKUP_TERMINAL_STATES.has(backupRunState(run))) return null;
    const progress = backupTransferProgress(run);
    if (progress.percent === null) return null;
    const nativeState = backupNativeEngineState(backupLiveIo(run));
    const phase = ["packing", "packing_pack", "refilling_spool"].includes(nativeState) ? "Packing" : nativeState === "hashing_pack" ? "Hashing" : ["validating", "validating_pack"].includes(nativeState) ? "Validating" : ["writing_native_volume", "writing_native_pack"].includes(nativeState) ? "Tape write" : ["reading_native_volume", "reading_native_pack"].includes(nativeState) ? "Readback" : progress.phase === "full_readback" ? "Readback" : progress.phase === "source_stability_check" ? "Final check" : progress.phase === "backup_write" ? "Write" : null;
    return phase ? phase + " " + backupPercentLabel(progress.percent) : null;
  }

  function backupReadbackSummary(run) {
    const runState = backupRunState(run);
    if (backupNativeEngineState(backupLiveIo(run)) === "reading_native_volume") return "Current volume readback in progress";
    if (["verified", "passed", "completed", "complete"].includes(runState)) return "Readback complete";
    if (pick(backupPreparationProgress(run), "stage") === "source_stability_check") return "Readback complete; final source check";
    if (runState === "waiting_for_media" && backupMediaIsReadback(run)) return "Readback tape needed";
    if (runState === "verifying") return "Readback in progress";
    if (BACKUP_TERMINAL_STATES.has(runState)) return "Readback not completed";
    return "Complete readback planned";
  }

  function backupFailureDetail(run) {
    const failure = pick(run, "failure_detail", "failure_class", "detail", "message") || backupEvidenceValue(run, "failure_detail", "detail", "message", "reason");
    if (!failure) return null;
    let evidence = failure;
    if (typeof evidence === "string" && /^[\s]*\{/.test(evidence)) {
      try {
        evidence = JSON.parse(evidence);
      } catch (_error) {
        return evidence;
      }
    }
    if (evidence && typeof evidence === "object") {
      const detail = pick(evidence, "detail", "message", "reason", "error");
      return detail && typeof detail !== "object" ? String(detail) : "Failure evidence was recorded without an operator-readable detail.";
    }
    return String(evidence);
  }

  function backupRunSuccessful(run) {
    return ["verified", "passed", "completed", "complete"].includes(backupRunState(run));
  }

  function backupRunCancelled(run) {
    return ["cancelled", "canceled"].includes(backupRunState(run));
  }

  function backupRunUnsuccessful(run) {
    return BACKUP_TERMINAL_STATES.has(backupRunState(run)) && !backupRunSuccessful(run) && !backupRunCancelled(run);
  }

  function backupSemanticState(run) {
    if (backupWaitingForOperator(run)) return "needs_tape";
    if (backupRunActive(run)) return "active";
    if (backupRunSuccessful(run)) return "protected";
    if (backupRunCancelled(run)) return "cancelled";
    return "unsuccessful";
  }

  function backupProfileKey(run) {
    const profileId = String(pick(run, "profile_id", "backup_profile_id") || "");
    return profileId ? "profile:" + profileId : "run:" + recordId(run);
  }

  function latestBackupAttempts() {
    const seen = new Set();
    return orderedBackupRuns().filter((run) => pick(run, "is_latest_attempt") !== false).filter((run) => {
      const key = backupProfileKey(run);
      if (seen.has(key)) return false;
      seen.add(key);
      return true;
    });
  }

  function backupWorkItems() {
    const ordered = orderedBackupRuns();
    const waiting = ordered.filter((run) => backupRunActive(run) && backupWaitingForOperator(run));
    const active = ordered.filter((run) => backupRunActive(run) && !backupWaitingForOperator(run));
    const failed = latestBackupAttempts().filter(backupRunUnsuccessful);
    return waiting.map((run) => ({
      kind: "waiting",
      run,
      title: backupRunProfileName(run) + (backupMediaIsReadback(run) ? " needs a tape for readback" : backupNeedsNextMedia(run) ? " needs the next tape" : " needs its first tape"),
      detail: backupRunStateLabel(run) + " · " + backupTapeSummary(run) + " · " + label(pick(run, "source_subpath", "source_path", "logical_root") || pick(backupProfileForRun(run), "source_subpath", "source_path", "logical_root"))
    })).concat(failed.map((run) => ({
      kind: "failed",
      run,
      title: backupRunProfileName(run) + " did not create a recovery point",
      detail: backupOperatorFailure(run)
    })), active.map((run) => {
      const progress = backupTableProgressLabel(run);
      return {
        kind: "active",
        run,
        title: backupRunProfileName(run) + " is in progress",
        detail: [backupRunStateLabel(run), progress, backupTapeSummary(run)].filter(Boolean).join(" · ")
      };
    }));
  }

  function renderBackupWorkCard(item) {
    const run = item.run;
    const id = recordId(run);
    const profile = backupProfileForRun(run);
    const profileId = String(pick(run, "profile_id", "backup_profile_id") || recordId(profile));
    const repeatAllowed = Boolean(profileId && profile && pick(profile, "enabled") !== false && backupCompressionSupported(profile) && backupDataDeliverySupported(profile) && backupDataDelivery(profile) === "disk_spool");
    const source = pick(run, "source_subpath", "source_path", "logical_root") || pick(profile, "source_subpath", "source_path", "logical_root") || "Source not reported";
    const progress = backupTableProgressLabel(run);
    const prewriteTerminal = backupTerminalBeforeMediaWrite(run);
    const primary = item.kind === "waiting" ? "Continue backup" : item.kind === "active" ? "View live progress" : "Review attempt";
    let actions = '<a class="button button-small' + (item.kind === "failed" ? "" : " button-primary") + '" href="#jobs/' + esc(id) + '">' + esc(primary) + "</a>";
    if (item.kind === "failed" && repeatAllowed) actions += '<button class="button button-small button-primary" type="button" data-action="start-backup" data-profile-id="' + esc(profileId) + '">' + (backupUsesLegacyWholeArchive(run) ? "Retry with Native v2" : prewriteTerminal ? "Restart backup" : "Retry same snapshot") + "</button>";
    if (item.kind === "failed") actions += '<button class="button button-small button-quiet" type="button" data-action="create-backup-profile" data-profile-id="' + esc(profileId) + '">Choose newer snapshot</button>';
    const activityAt = item.kind === "failed" ? pick(run, "finished_at", "started_at", "created_at") : pick(run, "started_at", "created_at", "finished_at");
    return '<article class="backup-work-card ' + esc(item.kind) + '"><header><span>' + status(backupRunStateLabel(run)) + '</span><time>' + esc(date(activityAt)) + '</time></header><h3>' + esc(item.title) + '</h3><code>' + esc(source) + '</code><p>' + esc(item.detail) + '</p><div class="backup-work-facts"><span><small>' + (prewriteTerminal ? "Selected tape" : "Tape") + '</small><strong>' + esc(prewriteTerminal ? backupCurrentTapeLabel(run) + " · untouched" : backupTapeSummary(run)) + '</strong></span><span><small>Progress</small><strong>' + esc(progress || backupRunStateLabel(run)) + '</strong></span></div><footer>' + actions + "</footer></article>";
  }

  function backupFilterMatches(run, filter) {
    if (filter === "all") return true;
    return backupSemanticState(run) === filter;
  }

  function backupRunMatches(run) {
    const runState = backupRunState(run);
    if (!backupFilterMatches(run, state.backupStateFilter)) return false;
    const query = state.backupQuery.trim().toLowerCase();
    if (!query) return true;
    return [
      recordId(run), backupRunProfileName(run), pick(run, "source_subpath", "source_path", "logical_root"),
      pick(run, "expected_cartridge_label", "cartridge_label"), pick(run, "expected_stable_id", "drive_stable_id"),
      runState, pick(run, "recovery_point_id")
    ].filter(Boolean).join(" ").toLowerCase().includes(query);
  }

  function applyBackupFilters() {
    const tableBody = document.querySelector("#backup-run-rows");
    if (!tableBody) return;
    let visible = 0;
    tableBody.querySelectorAll("tr[data-backup-run]").forEach((row) => {
      const queryMatches = !state.backupQuery.trim() || String(row.dataset.search || "").includes(state.backupQuery.trim().toLowerCase());
      const stateMatches = state.backupStateFilter === "all" || row.dataset.state === state.backupStateFilter;
      row.hidden = !(queryMatches && stateMatches);
      if (!row.hidden) visible += 1;
    });
    const countNode = document.querySelector("#backup-filter-count");
    if (countNode) countNode.textContent = visible + " of " + state.data.backupRuns.length + " runs";
    const emptyNode = document.querySelector("#backup-filter-empty");
    if (emptyNode) emptyNode.hidden = visible !== 0;
  }

  function renderBackupProfiles() {
    const profiles = state.data.backupProfiles;
    const cards = profiles.map((profile) => {
      const id = recordId(profile);
      const latest = orderedBackupRuns().find((run) => String(pick(run, "profile_id", "backup_profile_id") || "") === id);
      const active = orderedBackupRuns().find((run) => String(pick(run, "profile_id", "backup_profile_id") || "") === id && backupRunActive(run));
      const source = pick(profile, "source_subpath", "source_path", "logical_root") || "Source not reported";
      const retention = count(pick(profile, "retention_days")) || 28;
      const pool = pick(profile, "media_pool_name") || "any eligible scratch pool";
      const scheduled = pick(profile, "schedule_enabled") === true;
      const compressionSupported = backupCompressionSupported(profile);
      const deliverySupported = backupDataDeliverySupported(profile);
      const archivePolicy = backupCompressionLabel(profile) + " · " + backupDataDeliveryLabel(profile) + " · " + (backupSpanningEnabled(profile) ? "spans tapes as needed" : "one tape maximum");
      const action = active
        ? '<button class="button button-small button-primary" type="button" data-action="select-backup-run" data-id="' + esc(recordId(active)) + '">' + (backupWaitingForOperator(active) ? "Continue backup" : "View progress") + '</button>'
        : '<button class="button button-small button-primary" type="button" data-action="start-backup" data-profile-id="' + esc(id) + '"' + (pick(profile, "enabled") === false || !compressionSupported || !deliverySupported ? ' disabled title="Choose a new snapshot with supported compression and delivery settings."' : "") + '>' + (latest ? "Back up same snapshot" : "Start backup") + '</button>';
      const compatibility = compressionSupported && deliverySupported ? "" : '<small class="backup-profile-warning">This saved selection uses an unsupported legacy setting. Choose a new snapshot before starting it.</small>';
      return '<article class="backup-profile-card"><div class="backup-profile-mark" aria-hidden="true">◆</div><div class="backup-profile-copy"><span><strong>' + esc(backupProfileName(profile)) + '</strong>' + status(human(pick(profile, "enabled") === false ? "disabled" : !compressionSupported || !deliverySupported ? "needs new selection" : scheduled ? "scheduled exact snapshot" : "manual only")) + '</span><code>' + esc(source) + '</code><small>Exact read-only snapshot · saved ' + esc(date(pick(profile, "created_at"))) + '</small><small>' + (scheduled ? "Schedule repeats this exact snapshot; it does not select newer data" : "Manual start only") + '</small><small>Keep verified backup ' + retention + " days · " + esc(pool) + '</small><small>' + esc(archivePolicy) + '</small>' + compatibility + '</div><div class="backup-profile-actions"><span>' + (latest ? esc(backupRunStateLabel(latest)) + " · " + esc(date(pick(latest, "finished_at", "created_at", "started_at"))) : "Not backed up yet") + '</span><div class="backup-profile-action-row">' + action + '<button class="button button-small button-quiet" type="button" data-action="create-backup-profile" data-profile-id="' + esc(id) + '">Choose newer snapshot</button></div></div></article>';
    }).join("");
    return '<section class="panel backup-profiles"><div class="panel-head"><div><h2>Saved snapshot selections</h2><p>Each item points to one exact existing snapshot. It does not follow newer data automatically.</p></div><button class="button button-small" type="button" data-action="create-backup-profile">New backup</button></div><div class="backup-profile-list">' + (cards || '<div class="media-inline-empty">No snapshot has been selected yet. Choose a named ZFS snapshot folder to begin.</div>') + "</div></section>";
  }

  function renderBackupRunTable(runs) {
    const rows = runs.map((run) => {
      const id = recordId(run);
      const source = pick(run, "source_subpath", "source_path", "logical_root") || pick(backupProfileForRun(run), "source_subpath", "source_path", "logical_root");
      const tape = backupTapeSummary(run);
      const logical = backupEvidenceValue(run, "logical_bytes", "source_bytes");
      const progress = backupTableProgressLabel(run);
      const searchable = [id, backupRunProfileName(run), source, tape, backupRunState(run)].filter(Boolean).join(" ").toLowerCase();
      return '<tr class="row-action" tabindex="0" data-action="select-backup-run" data-backup-run data-id="' + esc(id) + '" data-state="' + esc(backupSemanticState(run)) + '" data-search="' + esc(searchable) + '"' + (backupRunMatches(run) ? "" : " hidden") + '><td class="primary-cell" data-label="Backup"><strong>' + esc(backupRunProfileName(run)) + '</strong><small>' + esc(label(source)) + '</small></td><td data-label="Status">' + status(backupRunStateLabel(run)) + (progress == null ? "" : '<small class="backup-table-progress">' + esc(progress) + '</small>') + '</td><td data-label="Tape">' + esc(tape) + '</td><td data-label="Data">' + esc(logical == null ? "Pending" : bytes(logical)) + '</td><td data-label="Activity">' + esc(date(pick(run, "finished_at", "started_at", "created_at"))) + "</td></tr>";
    }).join("");
    const filterOptions = [
      ["active", "In progress"],
      ["needs_tape", "Waiting on me"],
      ["unsuccessful", "Needs attention"],
      ["protected", "Protected"],
      ["cancelled", "Cancelled"]
    ].map(([value, name]) => '<option value="' + value + '"' + (state.backupStateFilter === value ? " selected" : "") + '>' + esc(name) + "</option>").join("");
    const visible = runs.filter(backupRunMatches).length;
    return '<section class="panel backup-run-table">' +
      '<div class="table-toolbar"><div class="toolbar-start">' +
      '<label class="search-field"><span class="sr-only">Search backup history</span><input id="backup-search" type="search" placeholder="Search backup, snapshot, or tape" value="' + esc(state.backupQuery) + '"></label>' +
      '<select class="select compact" id="backup-state-filter" aria-label="Filter backup history"><option value="all">All backup attempts</option>' + filterOptions + "</select>" +
      '</div><div class="toolbar-end"><span id="backup-filter-count">' + visible + " of " + runs.length + " runs</span></div></div>" +
      '<div class="table-scroll"><table class="data-table responsive-table"><thead><tr><th>Backup</th><th>Status</th><th>Tape</th><th>Data</th><th>Activity</th></tr></thead><tbody id="backup-run-rows">' + rows + "</tbody></table>" +
      '<div class="media-filter-empty" id="backup-filter-empty"' + (visible ? " hidden" : "") + ">No runs match the current filters.</div></div></section>";
  }

  function renderBackupEvidence(run) {
    const entries = backupEvidenceValue(run, "source_entry_count", "entry_count");
    const files = backupEvidenceValue(run, "file_count", "source_file_count");
    const logical = backupEvidenceValue(run, "logical_bytes", "source_bytes");
    const encoded = backupEvidenceValue(run, "encoded_bytes", "media_bytes", "bytes_written");
    const throughput = backupEvidenceValue(run, "throughput_bytes_per_second", "bytes_per_second");
    const volumes = backupRunVolumes(run);
    const cleanup = objectValue(objectValue(run, "result"), "cleanup");
    const cleanupAfter = objectValue(cleanup, "after");
    const cleanupStatus = pick(cleanup, "postcondition") === "ready_at_bot" && pick(cleanupAfter, "in_flight") === 0
      ? "Rewound to beginning · drive idle"
      : pick(cleanup, "postcondition") === "ready_at_bot" ? "Rewound to beginning" : null;
    const completePackBytes = backupRunEvents(run).filter((event) => String(pick(event, "event_type") || "").toLowerCase() === "spool_reclaimed").reduce((total, event) => total + Number(pick(objectValue(event, "evidence"), "reclaimed_bytes") || 0), 0);
    const values = [
      ["Source entries", entries],
      ["Files", files],
      ["Logical bytes", logical == null ? null : bytes(logical)],
      ["Encoded bytes", encoded == null ? null : bytes(encoded)],
      ["Complete packs written", completePackBytes > 0 ? bytes(completePackBytes) : null],
      ["Recorded average", throughput == null ? null : bytes(throughput) + "/s"],
      ["Source manifest", backupEvidenceValue(run, "source_manifest_sha256", "source_manifest_digest", "manifest_sha256")],
      ["Engine job", backupEvidenceValue(run, "backup_job_id", "engine_job_id", "bacula_job_id", "engine_operation_id")],
      ["Compression", backupCompressionLabel(run)],
      ["Delivery", backupDataDeliveryLabel(run)],
      ["Tapes used", volumes.length || null],
      ["Archive volumes", volumes.length ? volumes.map((volume) => volume.sequence + ". " + volume.label).join(" · ") : null],
      ["Recovery point", backupEvidenceValue(run, "recovery_point_id") || pick(run, "recovery_point_id")],
      ["Drive cleanup", cleanupStatus]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "");
    if (!values.length) return '<p class="recovery-evidence-pending">Evidence will appear as the source inventory, tape write, and readback complete.</p>';
    return '<div class="backup-evidence-grid">' + values.map(([name, value]) => '<div><span>' + esc(name) + '</span><strong' + (/manifest/i.test(name) ? ' class="digest-value"' : "") + '>' + esc(value) + "</strong></div>").join("") + "</div>";
  }

  function renderBackupOutcome(run) {
    const entries = backupEvidenceValue(run, "source_entry_count", "entry_count");
    const files = backupEvidenceValue(run, "file_count", "source_file_count");
    const logical = backupEvidenceValue(run, "logical_bytes", "source_bytes");
    const volumes = backupRunVolumes(run);
    const tape = volumes.length ? volumes.map((volume) => volume.label).join(", ") : backupTapeSummary(run);
    const runState = backupRunState(run);
    const successful = ["verified", "passed", "completed", "complete"].includes(runState);
    const unsuccessful = BACKUP_TERMINAL_STATES.has(runState) && !successful;
    const prewriteTerminal = backupTerminalBeforeMediaWrite(run);
    const selectedTape = backupCurrentTapeLabel(run);
    const measurement = (value, formatter) => value == null ? unsuccessful ? "Not measured" : successful ? "Not reported" : ["queued", "waiting_for_media", "preparing"].includes(runState) ? "Pending" : "Measuring…" : formatter(value);
    const readback = successful ? "Complete" : runState === "verifying" ? "In progress" : prewriteTerminal ? "Not started · tape untouched" : unsuccessful ? "Not completed" : "Pending";
    const values = [
      [entries == null ? "Files" : "Files and folders", measurement(entries == null ? files : entries, (value) => value)],
      ["Data", measurement(logical, bytes)],
      [prewriteTerminal ? "Selected tape" : volumes.length === 1 ? "Tape" : "Archive tapes", prewriteTerminal ? (selectedTape === "Not assigned" ? "Not selected" : selectedTape + " · untouched") : tape || "Not selected"],
      ...(prewriteTerminal ? [["Tape written", "0 B"]] : []),
      ["Compression", backupCompressionLabel(run)],
      ["Delivery", backupDataDeliveryLabel(run)],
      ["Physical readback", readback]
    ];
    return '<div class="backup-evidence-grid backup-outcome-grid">' + values.map(([name, value]) => '<div><span>' + esc(name) + '</span><strong>' + esc(value) + "</strong></div>").join("") + "</div>";
  }

  function renderBackupTimeline(run) {
    const events = backupRunEvents(run);
    if (!events.length) return '<div class="media-inline-empty">No detailed activity has been returned yet.</div>';
    return '<ol class="timeline backup-timeline">' + events.map((event) => {
      const evidence = objectValue(event, "evidence");
      const detail = pick(evidence, "detail", "message", "reason", "cartridge_label") || pick(event, "reason", "detail") || "Evidence recorded";
      return '<li class="timeline-item"><time class="timeline-time">' + esc(date(pick(event, "occurred_at", "created_at"))) + '</time><span class="timeline-marker" aria-hidden="true"></span><div class="timeline-copy"><strong>' + esc(human(pick(event, "event_type", "to_state", "phase") || "event")) + '</strong><span>' + esc(detail) + "</span></div></li>";
    }).join("") + "</ol>";
  }

  function renderBackupArtifacts(run) {
    const artifacts = backupRunArtifacts(run);
    if (!artifacts.length) return "";
    return '<section class="backup-detail-section"><div class="backup-section-head"><div><span>Retained evidence</span><h3>Artifacts</h3></div></div><ul class="detail-list recovery-artifact-list">' + artifacts.map((artifact) => {
      const digest = pick(artifact, "sha256", "digest_sha256", "digest");
      const size = pick(artifact, "size_bytes");
      return '<li><span><strong>' + esc(human(pick(artifact, "artifact_kind", "kind") || "artifact")) + '</strong><small>' + esc(size == null ? label(pick(artifact, "storage_ref", "path")) : bytes(size)) + '</small></span><strong class="digest-value">' + esc(label(digest)) + "</strong></li>";
    }).join("") + "</ul></section>";
  }

  function backupOperatorFailure(run) {
    const raw = String(backupFailureDetail(run) || "");
    if (!raw) return "TapeScale stopped before it could create a verified recovery point. Open technical details for the recorded cause.";
    const failureCode = String(backupEvidenceValue(run, "failure_code") || "");
    const writeBoundary = backupEvidenceValue(run, "media_write_started");
    const mediaWriteStarted = writeBoundary === true || String(writeBoundary).toLowerCase() === "true";
    if (failureCode === "tape_capacity_exhausted" || (mediaWriteStarted && /no space left on device|os error 28|end of (?:media|tape)/i.test(raw))) {
      const result = run && typeof run.result === "object" && run.result ? run.result : {};
      const cleanup = result.cleanup && typeof result.cleanup === "object" ? result.cleanup : {};
      const cleanupReady = cleanup.postcondition === "ready_at_bot" && cleanup.position_uncertain === false;
      const cleanupFact = cleanupReady
        ? "Rewind cleanup completed and the drive was recorded ready at beginning of tape."
        : "Cleanup did not prove the drive ready at beginning of tape; wait for physical motion to stop and reconcile the drive before reuse.";
      return "The physical tape reached end of media before the archive volume could be sealed. Completed packs were written, but this attempt is not a valid recovery point. " + cleanupFact + " Prepare the tape again so its physical LTO generation is detected, then restart with multi-tape continuation.";
    }
    if (/^Spool has |^loaded tape density is |^the loaded tape did not report/i.test(raw)) return raw;
    if (/complete (?:archive )?staging.*(?:needs?|requires?).*bytes|whole[- ]archive.*stag(?:e|ing).*(?:capacity|available|reserve)|staging needs approximately.*bytes.*available/i.test(raw)) {
      return "This legacy attempt required the complete archive to fit on the staging disk before tape motion, but the disk did not have enough usable space. The tape was not changed. Retry with Native v2, which uses a bounded rolling buffer instead of staging the whole backup.";
    }
    if (/\blease\b.*\b(?:expir|lost|fenc)|\b(?:expir|lost)\w*\b.*\blease\b|fencing token/i.test(raw)) {
      const mediaWriteNotStarted = writeBoundary === false || String(writeBoundary).toLowerCase() === "false";
      if (mediaWriteNotStarted) {
        const position = backupEvidenceValue(run, "position_uncertain");
        const positionUncertain = position === true || String(position).toLowerCase() === "true";
        const positionKnown = position === false || String(position).toLowerCase() === "false";
        if (positionUncertain) return "The backup stopped before any tape-motion or data-write command was dispatched, so the selected tape is untouched. This older record marked the drive uncertain; reconcile it once. Restarting the backup means temporary disk-pack staging starts over from the saved snapshot.";
        if (positionKnown) return "The backup stopped before any tape-motion or data-write command was dispatched. The selected tape is untouched and the known drive position was preserved. Restarting the backup means temporary disk-pack staging starts over from the saved snapshot.";
        return "The backup stopped before any tape-motion or data-write command was dispatched, so the selected tape is untouched. Confirm the drive is reconciled before restarting; temporary disk-pack staging starts over from the saved snapshot.";
      }
      if (mediaWriteStarted) return "A drive or tape lease expired after tape work began. Treat tape position as uncertain: inspect the loaded tape and reconcile the drive before preparing media and retrying.";
      return "A drive or tape lease expired while the backup was active. Inspect the loaded tape and reconcile the drive before retrying.";
    }
    if (/snapshot|source|read.?only|mount/i.test(raw)) return "The selected snapshot is no longer available exactly as saved. Restore its read-only mount, then create a new backup request.";
    if (/qualif|btape/i.test(raw)) return "The loaded drive and tape no longer have a current setup test. Prepare the tape again before retrying.";
    if (/permission|access denied|os error 13/i.test(raw)) return "TapeScale could not read the source or write its persistent work area. Check the mounted paths and container permissions.";
    if (/drive|device|medium|cartridge|volume|tape/i.test(raw)) return "The drive or tape changed while the backup was running. Check the loaded tape and drive status before retrying.";
    if (/bacula|catalog|postgres|sql/i.test(raw)) return "The backup engine or its catalog rejected this run. No verified recovery point was created.";
    return raw.length > 280 ? raw.slice(0, 277) + "…" : raw;
  }

  function renderBackupRunDetail(run) {
    if (!run) return '<section class="panel backup-run-detail backup-run-detail-empty"><span aria-hidden="true">▶</span><h2>Backup not found</h2><p>Return to the Backup Center and choose a retained backup.</p></section>';
    const id = recordId(run);
    const runState = backupRunState(run);
    const detailError = state.errors["backupRun:" + id];
    const allowedActions = objectValue(run, "allowed_actions");
    const canCancel = backupRunActive(run) && !pick(run, "cancel_requested_at") && pick(allowedActions, "cancel") === true;
    const canDelete = pick(allowedActions, "delete") === true;
    const successful = ["verified", "passed", "completed", "complete"].includes(runState);
    const terminal = BACKUP_TERMINAL_STATES.has(runState);
    const prewriteTerminal = backupTerminalBeforeMediaWrite(run);
    const failed = BACKUP_TERMINAL_STATES.has(runState) && !successful && !["cancelled", "canceled"].includes(runState);
    const failure = backupOperatorFailure(run);
    const recoveryPointId = String(backupEvidenceValue(run, "recovery_point_id") || pick(run, "recovery_point_id") || "");
    let notice = "";
    if (successful) notice = '<div class="notice success backup-run-notice"><span class="notice-icon" aria-hidden="true">✓</span><div class="notice-copy"><strong>Backup verified and cataloged for recovery</strong><span>Every tape in the archive was written, completely read back, and retained as one recovery point. Restore testing remains a separate assurance step.</span></div>' + (recoveryPointId ? '<div class="backup-complete-actions"><button class="button button-primary button-small" type="button" data-action="browse-backup-files" data-id="' + esc(recoveryPointId) + '">Browse backed-up files</button><button class="button button-small" type="button" data-action="select-recovery-point" data-id="' + esc(recoveryPointId) + '">Recovery options</button></div>' : "") + "</div>";
    else if (failed) notice = '<div class="notice danger backup-run-notice"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>' + esc(backupRunStateLabel(run)) + '</strong><span>' + esc(failure) + "</span></div></div>";
    else if (["cancelled", "canceled"].includes(runState)) notice = '<div class="notice warning backup-run-notice"><span class="notice-icon" aria-hidden="true">×</span><div class="notice-copy"><strong>Backup cancelled</strong><span>' + esc(failure || "The attempt did not establish a recovery point. Previously valid backups remain unchanged.") + "</span></div></div>";
    const cancel = canCancel ? '<button class="button button-danger button-small" type="button" data-action="cancel-backup-run" data-id="' + esc(id) + '">Cancel run</button>' : "";
    const volumes = backupRunVolumes(run);
    const assignment = prewriteTerminal
      ? '<span><strong>' + esc(backupCurrentTapeLabel(run) + " · untouched") + '</strong><small class="backup-volume-summary">No tape-motion or data-write command was dispatched</small></span>'
      : volumes.length
        ? '<span><strong>' + esc(volumes.length + " tape" + (volumes.length === 1 ? "" : "s")) + '</strong><small class="backup-volume-summary">' + volumes.map((volume) => esc(volume.sequence + ". " + volume.label)).join(" · ") + "</small></span>"
        : '<span><strong>Not selected</strong><small>Choose a prepared scratch tape</small></span>';
    const detailFailure = detailError ? '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load retained run evidence</strong><span>' + esc(errorMessage(detailError)) + ' Live progress may be incomplete until this succeeds.</span></div><button class="button button-small" type="button" data-action="retry-backup-run" data-id="' + esc(id) + '">Reload details</button></div>' : "";
    const requestedAt = pick(run, "created_at");
    const startedAt = pick(run, "started_at");
    const technical = '<details class="backup-technical"><summary><span><strong>Technical details</strong><small>Request identity, engine evidence, and complete activity history</small></span></summary><div class="backup-technical-body"><dl class="vault-facts"><dt>Request ID</dt><dd class="mono">' + esc(id) + '</dd><dt>Requested</dt><dd>' + esc(date(requestedAt)) + '</dd>' + (startedAt ? '<dt>Started</dt><dd>' + esc(date(startedAt)) + "</dd>" : "") + '<dt>Raw state</dt><dd>' + esc(runState) + '</dd>' + (backupFailureDetail(run) ? '<dt>Recorded failure</dt><dd>' + esc(backupFailureDetail(run)) + "</dd>" : "") + '</dl><section class="backup-detail-section"><div class="backup-section-head"><div><span>Engine evidence</span><h3>Recorded facts</h3></div></div>' + renderBackupEvidence(run) + '</section><section class="backup-detail-section"><div class="backup-section-head"><div><span>Complete history</span><h3>Activity</h3></div></div>' + renderBackupTimeline(run) + "</section>" + renderBackupArtifacts(run) + "</div></details>";
    const outcome = terminal ? '<section class="backup-detail-section backup-result-section"><div class="backup-section-head"><div><span>At a glance</span><h3>' + (successful ? "Verified backup" : "Attempt summary") + '</h3></div></div>' + renderBackupOutcome(run) + "</section>" : "";
    const profile = backupProfileForRun(run);
    const profileId = String(pick(run, "profile_id", "backup_profile_id") || recordId(profile));
    const repeatAllowed = Boolean(profileId && profile && pick(profile, "enabled") !== false && backupCompressionSupported(profile) && backupDataDeliverySupported(profile) && backupDataDelivery(profile) === "disk_spool");
    const legacyWholeArchive = backupUsesLegacyWholeArchive(run);
    const legacyUpgrade = terminal && legacyWholeArchive
      ? '<div class="notice info backup-run-notice"><span class="notice-icon" aria-hidden="true">↻</span><div class="notice-copy"><strong>This is a retained Native v1 attempt</strong><span>Its whole-archive staging rule remains visible as historical evidence. A new retry uses Native v2 bounded rolling packs and does not require the entire backup to fit on the staging disk.</span></div></div>'
      : "";
    const repeat = terminal && repeatAllowed ? '<button class="button button-primary button-small" type="button" data-action="start-backup" data-profile-id="' + esc(profileId) + '">' + (successful ? "Back up same snapshot" : legacyWholeArchive ? "Retry with Native v2" : prewriteTerminal ? "Restart backup" : "Retry same snapshot") + "</button>" : "";
    const newer = terminal ? '<button class="button button-small" type="button" data-action="create-backup-profile" data-profile-id="' + esc(profileId) + '">Choose newer snapshot</button>' : "";
    const remove = canDelete ? '<button class="button button-danger button-small" type="button" data-action="delete-backup-run" data-id="' + esc(id) + '">Delete job</button>' : "";
    const release = state.data.backupRunDetails[id]?.spool_release;
    let spoolAction = "";
    if (terminal && !successful && release) {
      if (release.state === "queued") spoolAction = '<span role="status">Waiting for worker to release spool space…</span>';
      else if (release.state === "released") spoolAction = '<span role="status">Temporary packs released</span>';
      else if (["retained", "blocked"].includes(release.state)) {
        const amount = release.staged_bytes > 0 ? " · " + bytes(release.staged_bytes) + " recorded" : "";
        spoolAction = '<button class="button button-small" type="button" data-action="release-spool" data-id="' + esc(id) + '">Release spool space' + esc(amount) + '</button>';
        if (release.state === "blocked") spoolAction += '<span class="notice danger">' + esc(release.detail) + '</span>';
      }
    }
    const actions = cancel || repeat || newer || remove || spoolAction ? '<div class="backup-run-actions">' + cancel + repeat + newer + spoolAction + remove + "</div>" : "";
    const timing = startedAt ? "Started " + date(startedAt) : "Requested " + date(requestedAt);
    return '<article class="panel backup-run-detail"><header class="job-header backup-job-header"><div><div class="job-kicker"><span class="backup-kind-badge">Full backup</span><span class="backup-kind-badge secondary">' + esc(backupCompressionLabel(run)) + '</span><span class="backup-kind-badge secondary">' + esc(backupDataDeliveryLabel(run)) + '</span>' + status(backupRunStateLabel(run)) + '</div><h1>' + esc(backupRunProfileName(run)) + '</h1><p>' + esc(timing) + '</p></div><div class="job-summary"><div><span>Source snapshot</span><strong>' + esc(label(pick(run, "source_subpath", "source_path", "logical_root") || pick(backupProfileForRun(run), "source_subpath", "source_path", "logical_root"))) + '</strong></div><div><span>' + (prewriteTerminal ? "Selected tape" : "Archive tapes") + '</span>' + assignment + '</div><div><span>Media policy</span><strong>' + esc(backupSpanningEnabled(run) ? "Span as needed" : "Single tape") + '</strong></div><div><span>Verification</span><strong>' + esc(backupReadbackSummary(run)) + '</strong></div></div></header><div class="panel-body backup-primary-body">' + detailFailure + notice + legacyUpgrade + renderBackupCurrentOperation(run) + actions + "</div>" + renderBackupPhaseTrack(run) + '<div class="panel-body backup-secondary-body">' + outcome + technical + "</div></article>";
  }

  function renderBackupWorkQueue() {
    const items = backupWorkItems();
    const needs = items.filter((item) => item.kind !== "active");
    const active = items.filter((item) => item.kind === "active");
    if (!items.length) {
      return '<section class="panel backup-work-clear"><span aria-hidden="true">✓</span><div><h2>No backup needs attention</h2><p>There is no active transfer, tape handoff, or unresolved latest attempt.</p></div></section>';
    }
    let html = '<section class="section backup-work-queue"><div class="section-head"><div><h2>Current backup work</h2><p>Operator handoffs first, then live transfers and unresolved latest attempts.</p></div><span>' + esc(items.length + " current") + "</span></div>";
    if (needs.length) html += '<div class="backup-work-group"><div class="backup-work-group-head"><h3>Needs you</h3><span>' + needs.length + '</span></div><div class="backup-work-grid">' + needs.map(renderBackupWorkCard).join("") + "</div></div>";
    if (active.length) html += '<div class="backup-work-group"><div class="backup-work-group-head"><h3>In progress</h3><span>' + active.length + '</span></div><div class="backup-work-grid">' + active.map(renderBackupWorkCard).join("") + "</div></div>";
    return html + "</section>";
  }

  function renderJobs() {
    const profiles = state.data.backupProfiles;
    const runs = orderedBackupRuns();
    const selected = state.route === "jobs" ? selectedBackupRun() : null;
    const routeId = backupRunRouteId();
    if (routeId) {
      const back = '<a class="button button-quiet" href="#jobs">← Back to Backup Center</a>';
      const heading = selected && recordId(selected) === routeId ? backupRunProfileName(selected) : "Backup progress";
      return pageHead(heading, "Live status, next action, and verified result for this backup.", back + refreshButton()) + noticeFor("backupRuns") + '<section class="section backup-run-route">' + renderBackupRunDetail(selected && recordId(selected) === routeId ? selected : null) + "</section>";
    }
    const active = runs.filter(backupRunActive).length;
    const waiting = runs.filter(backupWaitingForOperator).length;
    const failed = latestBackupAttempts().filter(backupRunUnsuccessful).length;
    const latestVerified = runs.find(backupRunSuccessful);
    const create = '<button class="button button-primary" type="button" data-action="create-backup-profile">New backup</button>';
    let html = pageHead("Backup Center", "Start a backup, continue tape handoffs, and watch every active archive through physical readback.", refreshButton() + create);
    html += noticeFor("backupProfiles") + noticeFor("backupRuns");
    html += '<section class="panel metric-strip backup-metrics"><div class="metric"><span>Saved selections</span><strong>' + profiles.length + '</strong><small>Exact snapshots</small></div><div class="metric"><span>Backups running</span><strong>' + active + '</strong><small>Including tape waits</small></div><div class="metric"><span>Needs you</span><strong>' + (waiting + failed) + '</strong><small>' + esc(waiting + " tape wait" + (waiting === 1 ? "" : "s") + " · " + failed + " unresolved") + '</small></div><div class="metric"><span>Latest protected</span><strong class="backup-metric-date">' + esc(latestVerified ? date(pick(latestVerified, "finished_at", "created_at")) : "None") + "</strong><small>Complete readback</small></div></section>";
    html += renderBackupWorkQueue();
    html += renderBackupProfiles();
    if (!runs.length) return html + empty("No backups yet", state.errors.backupRuns ? "Backup history could not be loaded." : "Choose a snapshot, then continue through tape selection to start the first backup.", create);
    html += '<section class="section"><div class="section-head"><div><h2>Backup history</h2><p>Recent retained attempts. Use the grouped filter to find operational outcomes.</p></div><span class="status ' + (failed ? "failed" : active ? "running" : "ready") + '">' + (failed ? failed + " unresolved latest" : active ? active + " active" : "Current work clear") + "</span></div>" + renderBackupRunTable(runs) + "</section>";
    return html;
  }

  function mediaName(item) {
    return pick(item, "internal_label", "internalLabel", "label", "id");
  }

  function objectValue(source, ...keys) {
    const value = pick(source, ...keys);
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  }

  function arrayValue(source, ...keys) {
    if (!source || typeof source !== "object") return [];
    for (const key of keys) {
      if (Array.isArray(source[key])) return source[key];
    }
    return [];
  }

  function mediaRouteId() {
    const parts = location.hash.slice(1).split("/");
    if (parts[0] !== "tapes" || !parts[1]) return null;
    try {
      return decodeURIComponent(parts.slice(1).join("/"));
    } catch (_) {
      return null;
    }
  }

  function mediaReuseState(item) {
    return String(pick(item, "reuse_state") || "").toLowerCase();
  }

  function mediaReuseAssessment(item) {
    switch (mediaReuseState(item)) {
      case "physically_blocked": return "Overwrite physically blocked";
      case "reserved": return "Reserved by active work";
      case "needs_reconciliation": return "Reuse evidence incomplete";
      case "protected": return "Blocked by protection";
      case "drive_evaluation_required": return "Exact-drive check required";
      default: return "Not evaluated";
    }
  }

  function mediaConfirmedLocationKnown(item) {
    const nested = item && typeof item === "object" && item.confirmed_location && typeof item.confirmed_location === "object"
      ? item.confirmed_location
      : item && typeof item === "object" && item.location && typeof item.location === "object" ? item.location : null;
    return Boolean(pick(item, "confirmed_location_id", "location_id") || pick(nested, "id", "uuid"));
  }

  function mediaOperationalState(item) {
    const explicit = pick(item, "operational_state");
    if (explicit) return String(explicit).toLowerCase();
    const health = String(pick(item, "health_status", "health") || "unknown").toLowerCase();
    const identity = String(pick(item, "identity_status") || "unknown").toLowerCase();
    const reuse = mediaReuseState(item);
    if (pick(item, "reserved_by") || reuse === "reserved") return "reserved";
    if (count(pick(item, "active_holds", "hold_count")) > 0) return "held";
    if (health === "write_in_progress") return "writing";
    if (["qualification_interrupted", "qualification_failed", "write_unverified", "quarantined", "failed"].includes(health)) return "needs_attention";
    if (["foreign", "mismatch"].includes(identity)) return "identity_conflict";
    if (pick(item, "catalog_reconciled") === false || pick(item, "dependency_graph_truncated") === true) return "catalog_review";
    if (pick(item, "has_content") === true && identity === "unknown") return "identity_review";
    if (pick(item, "has_content") === true && !mediaConfirmedLocationKnown(item)) return "custody_review";
    if (reuse === "protected" || mediaRecoveryPointCount(item) > 0 || count(pick(item, "indefinite_archive_claims", "indefinite_claims")) > 0) return "protected";
    if (health === "qualified_scratch") return "prepared_scratch";
    if (["written_verified", "verified"].includes(health)) return "verified_archive";
    if (pick(item, "has_content") === true) return "contains_data";
    if (identity === "reconciled") return "reconciled";
    return "registered";
  }

  function mediaAttentionRequired(item) {
    return ["held", "needs_attention", "identity_conflict", "catalog_review", "identity_review", "custody_review"].includes(mediaOperationalState(item));
  }

  function mediaRecoveryPointCount(item) {
    const retained = count(pick(item, "retained_recovery_points", "retained_recovery_point_count"));
    const dependent = count(pick(item, "dependent_recovery_points", "dependent_recovery_point_count"));
    return retained + dependent;
  }

  function mediaProtectionState(item) {
    if (count(pick(item, "active_holds", "hold_count")) > 0) return "held";
    if (pick(item, "dependency_graph_truncated") === true || mediaRecoveryPointCount(item) > 0 || count(pick(item, "indefinite_archive_claims", "indefinite_claims")) > 0 || mediaOperationalState(item) === "protected") return "protected";
    return "unprotected";
  }

  function mediaPoolId(item) {
    const pool = objectValue(item, "pool");
    return String(pick(item, "pool_id") || pick(pool, "id", "uuid") || "unassigned");
  }

  function mediaPoolName(item) {
    const pool = objectValue(item, "pool");
    return pick(item, "pool_name") || pick(pool, "name") || "Unassigned";
  }

  function mediaLocationId(item) {
    const locationRecord = objectValue(item, "location", "confirmed_location");
    return String(pick(item, "confirmed_location_id", "location_id") || pick(locationRecord, "id", "uuid") || "unknown");
  }

  function mediaLocationName(item) {
    const locationRecord = objectValue(item, "location", "confirmed_location");
    return pick(item, "confirmed_location_name", "location_name") || pick(locationRecord, "name") || "Unknown / unlocated";
  }

  function orderedMedia() {
    return state.data.media.slice().sort((left, right) => {
      const leftAttention = mediaAttentionRequired(left) ? 0 : 1;
      const rightAttention = mediaAttentionRequired(right) ? 0 : 1;
      return leftAttention - rightAttention || String(mediaName(left) || "").localeCompare(String(mediaName(right) || ""));
    });
  }

  function selectedMedia() {
    const inventory = orderedMedia();
    const requested = mediaRouteId() || state.selectedMediaId;
    const selected = requested && inventory.find((item) => recordId(item) === requested || String(mediaName(item)) === requested);
    const item = selected || inventory[0] || null;
    if (item) state.selectedMediaId = recordId(item);
    return item;
  }

  function mediaDetail(id) {
    return id ? state.data.mediaDetails[id] || null : null;
  }

  async function loadMediaDetail(id, force) {
    if (!id || state.mediaDetailLoading.has(id) || (!force && mediaDetail(id))) return;
    const errorKey = "mediaDetail:" + id;
    state.mediaDetailLoading.add(id);
    delete state.errors[errorKey];
    try {
      const payload = await request(endpoints.media + "/" + encodeURIComponent(id));
      const detail = payload && payload.media && typeof payload.media === "object" ? payload.media : payload;
      state.data.mediaDetails[id] = detail && typeof detail === "object" ? detail : {};
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    } finally {
      state.mediaDetailLoading.delete(id);
    }
    if (state.route === "tapes" && recordId(selectedMedia()) === id) render();
  }

  async function selectMedia(id) {
    if (!id) return;
    state.selectedMediaId = id;
    const target = "#tapes/" + encodeURIComponent(id);
    if (location.hash !== target) location.hash = target;
    else render();
    await loadMediaDetail(id);
  }

  function mediaFilterValue(value) {
    return String(value == null ? "" : value).toLowerCase().replace(/[^a-z0-9._:-]+/g, "-");
  }

  function mediaSearchText(item) {
    const latestVerification = objectValue(item, "latest_verification");
    return [
      recordId(item), mediaName(item), pick(item, "barcode", "serial_number"),
      pick(item, "media_generation", "generation"), pick(item, "media_format", "format"),
      mediaPoolName(item), mediaLocationName(item), mediaOperationalState(item),
      mediaReuseState(item), mediaReuseAssessment(item),
      pick(item, "identity_status"), pick(item, "health_status", "health"), pick(item, "on_tape_identity"),
      pick(item, "catalog_reconciled"), pick(item, "dependency_graph_truncated"),
      pick(item, "latest_verification_outcome", "verification_outcome") || pick(latestVerification, "outcome", "status")
    ].filter(Boolean).join(" ").toLowerCase();
  }

  function applyMediaFilters() {
    const catalog = document.querySelector("#media-inventory-list");
    if (!catalog) return;
    const query = state.mediaQuery.trim().toLowerCase();
    let visible = 0;
    catalog.querySelectorAll(".media-inventory-item").forEach((button) => {
      const matches = (!query || String(button.dataset.search || "").includes(query)) &&
        (state.mediaPoolFilter === "all" || button.dataset.pool === state.mediaPoolFilter) &&
        (state.mediaStatusFilter === "all" || button.dataset.status === state.mediaStatusFilter) &&
        (state.mediaLocationFilter === "all" || button.dataset.location === state.mediaLocationFilter) &&
        (state.mediaIdentityFilter === "all" || button.dataset.identity === state.mediaIdentityFilter) &&
        (state.mediaHealthFilter === "all" || button.dataset.health === state.mediaHealthFilter) &&
        (state.mediaProtectionFilter === "all" || button.dataset.protection === state.mediaProtectionFilter);
      button.hidden = !matches;
      if (matches) visible += 1;
    });
    const node = document.querySelector("#media-filter-count");
    if (node) node.textContent = visible + " of " + state.data.media.length + " cartridges";
    const noResults = document.querySelector("#media-filter-empty");
    if (noResults) noResults.hidden = visible !== 0;
  }

  function renderMediaPools() {
    const pools = state.data.mediaPools;
    const cards = pools.map((pool) => {
      const id = recordId(pool);
      const cartridges = pick(pool, "cartridge_count", "media_count");
      const inferred = state.data.media.filter((item) => mediaPoolId(item) === id).length;
      const purpose = pick(pool, "purpose") || "routine";
      const indefinite = pick(pool, "indefinite_retention") === true;
      return '<article class="media-pool-card"><div><span class="media-pool-mark" aria-hidden="true">' + (indefinite ? "∞" : "P") + '</span><span><small>' + esc(human(purpose)) + '</small><strong>' + esc(label(pick(pool, "name"))) + '</strong></span></div><div><strong>' + esc(cartridges == null ? inferred : count(cartridges)) + '</strong><small>cartridges</small></div></article>';
    }).join("");
    return '<section class="panel media-pools"><div class="panel-head"><div><h2>Retention pools</h2><p>Administrative grouping and retention intent. Assignment never changes tape content.</p></div><button class="button button-small" type="button" data-action="create-media-pool">Create pool</button></div><div class="media-pool-grid">' + (cards || '<div class="media-inline-empty">No pools yet. Create one to group cartridges by retention purpose.</div>') + "</div></section>";
  }

  function renderMediaInventoryItem(item, selectedId) {
    const id = recordId(item);
    const active = id === selectedId;
    const stateValue = mediaOperationalState(item);
    const protectionCount = mediaRecoveryPointCount(item);
    const holds = count(pick(item, "active_holds", "hold_count"));
    const format = pick(item, "media_format", "format") || (pick(item, "media_generation", "generation") ? "LTO-" + pick(item, "media_generation", "generation") : null);
    return '<button class="media-inventory-item' + (active ? " active" : "") + '" type="button" aria-pressed="' + (active ? "true" : "false") + '" data-action="select-media" data-id="' + esc(id) + '" data-search="' + esc(mediaSearchText(item)) + '" data-pool="' + esc(mediaFilterValue(mediaPoolId(item))) + '" data-status="' + esc(mediaFilterValue(stateValue)) + '" data-location="' + esc(mediaFilterValue(mediaLocationId(item))) + '" data-identity="' + esc(mediaFilterValue(pick(item, "identity_status") || "unknown")) + '" data-health="' + esc(mediaFilterValue(pick(item, "health_status", "health") || "unknown")) + '" data-protection="' + esc(mediaProtectionState(item)) + '"><span class="media-tape-glyph" aria-hidden="true"><i></i><i></i></span><span class="media-inventory-copy"><span><strong>' + esc(label(mediaName(item))) + '</strong>' + status(human(stateValue)) + '</span><small>' + esc(label(format)) + " · " + esc(mediaPoolName(item)) + " · " + esc(mediaLocationName(item)) + '</small><span class="media-item-signals"><em>' + protectionCount + " recovery point" + (protectionCount === 1 ? "" : "s") + '</em><em>' + holds + " active hold" + (holds === 1 ? "" : "s") + '</em></span></span><span class="media-item-chevron" aria-hidden="true">›</span></button>';
  }

  function renderMediaCatalog(inventory, selectedId) {
    const pools = [{ id: "unassigned", name: "Unassigned" }].concat(state.data.mediaPools.map((pool) => ({ id: recordId(pool), name: label(pick(pool, "name")) })));
    const locations = [];
    const states = [];
    const identities = [];
    const healthStates = [];
    inventory.forEach((item) => {
      if (!locations.some((entry) => entry.id === mediaLocationId(item))) locations.push({ id: mediaLocationId(item), name: mediaLocationName(item) });
      const itemState = mediaOperationalState(item);
      const identity = String(pick(item, "identity_status") || "unknown").toLowerCase();
      const health = String(pick(item, "health_status", "health") || "unknown").toLowerCase();
      if (!states.includes(itemState)) states.push(itemState);
      if (!identities.includes(identity)) identities.push(identity);
      if (!healthStates.includes(health)) healthStates.push(health);
    });
    const option = (value, name, selected) => '<option value="' + esc(mediaFilterValue(value)) + '"' + (selected === mediaFilterValue(value) ? " selected" : "") + '>' + esc(name) + "</option>";
    const poolFilter = '<select class="select compact" id="media-pool-filter" aria-label="Filter by pool"><option value="all">All pools</option>' + pools.map((pool) => option(pool.id, pool.name, state.mediaPoolFilter)).join("") + "</select>";
    const stateFilter = '<select class="select compact" id="media-status-filter" aria-label="Filter by operational state"><option value="all">All states</option>' + states.sort().map((value) => option(value, human(value), state.mediaStatusFilter)).join("") + "</select>";
    const locationFilter = '<select class="select compact" id="media-location-filter" aria-label="Filter by location"><option value="all">All locations</option>' + locations.sort((a, b) => a.name.localeCompare(b.name)).map((locationRecord) => option(locationRecord.id, locationRecord.name, state.mediaLocationFilter)).join("") + "</select>";
    const identityFilter = '<select class="select compact" id="media-identity-filter" aria-label="Filter by identity"><option value="all">All identities</option>' + identities.sort().map((value) => option(value, human(value), state.mediaIdentityFilter)).join("") + "</select>";
    const healthFilter = '<select class="select compact" id="media-health-filter" aria-label="Filter by health"><option value="all">All health states</option>' + healthStates.sort().map((value) => option(value, human(value), state.mediaHealthFilter)).join("") + "</select>";
    const protectionFilter = '<select class="select compact" id="media-protection-filter" aria-label="Filter by protection"><option value="all">All protection</option>' + [["protected", "Protected"], ["held", "Held"], ["unprotected", "Unprotected"]].map(([value, name]) => option(value, name, state.mediaProtectionFilter)).join("") + "</select>";
    return '<aside class="panel media-catalog"><div class="panel-head"><div><h2>Cartridge inventory</h2><p id="media-filter-count">' + inventory.length + " of " + inventory.length + ' cartridges</p></div></div><div class="media-catalog-tools"><label class="search-field"><span class="sr-only">Search cartridge inventory</span><input id="media-search" type="search" value="' + esc(state.mediaQuery) + '" placeholder="Label, identity, barcode, pool…" autocomplete="off"></label><div class="media-filter-row">' + poolFilter + stateFilter + locationFilter + identityFilter + healthFilter + protectionFilter + '</div></div><div class="media-inventory-list" id="media-inventory-list">' + inventory.map((item) => renderMediaInventoryItem(item, selectedId)).join("") + '</div><div class="media-inline-empty" id="media-filter-empty" hidden>No cartridges match these filters.</div></aside>';
  }

  function mediaDetailParts(summary, detail) {
    const cartridge = Object.assign({}, summary || {}, objectValue(detail, "cartridge"));
    return {
      cartridge,
      pool: Object.assign({}, objectValue(cartridge, "pool"), objectValue(detail, "pool")),
      location: Object.assign({}, objectValue(cartridge, "confirmed_location", "location"), objectValue(detail, "confirmed_location", "location")),
      protection: objectValue(detail, "protection", "retention"),
      volumes: arrayValue(detail, "volumes", "content_volumes"),
      recoveryPoints: arrayValue(detail, "dependent_recovery_points").concat(arrayValue(detail, "recovery_points")),
      holds: arrayValue(detail, "holds"),
      verifications: arrayValue(detail, "verifications", "verification_history"),
      events: arrayValue(detail, "custody_events").concat(arrayValue(detail, "operations"), arrayValue(detail, "audit_events")),
      truncation: objectValue(detail, "truncation"),
      caps: objectValue(detail, "caps", "capabilities")
    };
  }

  function uniqueByIdentity(records) {
    const seen = new Set();
    return records.filter((record, index) => {
      const identity = recordId(record) || String(pick(record, "digest", "occurred_at", "created_at") || index);
      if (seen.has(identity)) return false;
      seen.add(identity);
      return true;
    });
  }

  function mediaStateVersion(parts) {
    return Number(pick(parts.cartridge, "state_version") || 0);
  }

  function invalidateMediaReuseEvaluations(cartridgeId) {
    const prefix = cartridgeId ? String(cartridgeId) + ":" : null;
    Object.keys(state.data.mediaReuseEvaluations).forEach((key) => {
      if (!prefix || key.startsWith(prefix)) delete state.data.mediaReuseEvaluations[key];
    });
    Object.keys(state.mediaReuseEvaluatedAt).forEach((key) => {
      if (!prefix || key.startsWith(prefix)) delete state.mediaReuseEvaluatedAt[key];
    });
  }

  function mediaDetailFact(name, value, mono) {
    return '<div><small>' + esc(name) + '</small><strong' + (mono ? ' class="mono"' : "") + '>' + esc(label(value)) + "</strong></div>";
  }

  function renderMediaReuseEvaluation(id) {
    const driveId = state.mediaReuseDriveByMedia[id];
    const key = driveId ? id + ":" + driveId : null;
    const loadingEval = key && state.mediaReuseLoading.has(key);
    const payload = key && state.data.mediaReuseEvaluations[key];
    const evaluation = payload && payload.evaluation && typeof payload.evaluation === "object" ? payload.evaluation : payload;
    if (loadingEval) return '<section class="media-dossier-section media-reuse"><div class="media-section-head"><div><span class="media-section-kicker">Decision evidence</span><h3>Exact-drive reuse evaluation</h3></div></div><div class="media-evaluation-loading"><span></span><div><strong>Evaluating cartridge and drive</strong><small>TapeScale is resolving physical, retention, and dependency blockers.</small></div></div></section>';
    const evaluatedAt = key ? Number(state.mediaReuseEvaluatedAt[key]) : 0;
    const evaluationVersion = Number(pick(evaluation, "state_version"));
    const currentVersion = currentMediaStateVersion(id);
    const evaluationCurrent = evaluation && typeof evaluation === "object" && Number.isFinite(evaluationVersion) && evaluationVersion === currentVersion && evaluatedAt > 0 && Date.now() - evaluatedAt <= 90000;
    if (evaluation && !evaluationCurrent) {
      return '<section class="media-dossier-section media-reuse"><div class="media-section-head"><div><span class="media-section-kicker">Decision evidence</span><h3>Exact-drive reuse evaluation</h3></div><button class="button button-small" type="button" data-action="open-media-reuse" data-id="' + esc(id) + '">Run fresh evaluation</button></div><div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Previous decision expired</strong><span>Cartridge or drive state may have changed. TapeScale will not present the cached result as current.</span></div></div></section>';
    }
    if (!evaluation || typeof evaluation !== "object") {
      return '<section class="media-dossier-section media-reuse"><div class="media-section-head"><div><span class="media-section-kicker">Decision evidence</span><h3>Exact-drive reuse evaluation</h3></div><button class="button button-small" type="button" data-action="open-media-reuse" data-id="' + esc(id) + '">Evaluate with drive</button></div><div class="media-safety-boundary"><span aria-hidden="true">✓</span><div><strong>Read-only safety decision</strong><p>Select the exact physical drive to test compatibility, active holds, retained recovery points, and content dependencies. This evaluation does not change the cartridge.</p></div></div></section>';
    }
    const allowed = pick(evaluation, "allowed", "eligible", "reuse_allowed") === true;
    const blockers = arrayValue(evaluation, "blockers", "reasons");
    const affected = arrayValue(evaluation, "affected_recovery_points", "recovery_points");
    const drive = objectValue(evaluation, "selected_drive", "drive");
    const decision = allowed ? "Eligible for a future separately authorized write" : "Reuse is blocked";
    const blockerList = blockers.length ? '<ul class="media-blocker-list">' + blockers.map((blocker) => '<li><span aria-hidden="true">!</span><div><strong>' + esc(label(typeof blocker === "string" ? blocker : pick(blocker, "code", "title") || "Blocker")) + '</strong><p>' + esc(label(typeof blocker === "string" ? blocker : pick(blocker, "message", "detail", "reason"))) + "</p></div></li>").join("") + "</ul>" : '<p class="media-inline-empty compact">No blockers were returned for this exact cartridge and drive pairing.</p>';
    const affectedList = affected.length ? '<div class="media-affected-list"><h4>Affected recovery points</h4>' + affected.map((point) => '<div><strong>' + esc(label(pick(point, "dataset_name", "source", "name", "id"))) + '</strong><span>' + esc(date(pick(point, "recovery_time", "created_at"))) + " · " + esc(label(pick(point, "relation", "dependency_kind", "dependency", "reason", "status"))) + "</span></div>").join("") + "</div>" : "";
    return '<section class="media-dossier-section media-reuse"><div class="media-section-head"><div><span class="media-section-kicker">Decision evidence</span><h3>Exact-drive reuse evaluation</h3></div><button class="button button-small" type="button" data-action="open-media-reuse" data-id="' + esc(id) + '">Evaluate another drive</button></div><div class="media-decision ' + (allowed ? "allowed" : "blocked") + '"><span aria-hidden="true">' + (allowed ? "✓" : "!") + '</span><div><small>Decision for ' + esc(label(pick(drive, "stable_id", "name", "device") || driveId)) + '</small><strong>' + esc(decision) + '</strong><p>' + (allowed ? "No reported policy or compatibility blocker. A separate write workflow must still authorize any media mutation." : "TapeScale will not present a write path while any blocker remains.") + "</p></div></div>" + blockerList + affectedList + "</section>";
  }

  function renderMediaHolds(id, parts) {
    const holds = parts.holds.slice().sort((left, right) => new Date(pick(right, "created_at") || 0) - new Date(pick(left, "created_at") || 0));
    const partial = pick(parts.truncation, "holds") === true;
    const rows = holds.map((hold) => {
      const holdState = String(pick(hold, "state", "status") || (pick(hold, "released_at") ? "released" : pick(hold, "active") === false ? "expired" : "active")).toLowerCase();
      const active = pick(hold, "active") != null
        ? pick(hold, "active") === true
        : !pick(hold, "released_at") && !["released", "expired", "inactive"].includes(holdState);
      const kind = String(pick(hold, "kind", "type") || "manual").toLowerCase();
      const directCartridgeHold = String(pick(hold, "cartridge_id") || "") === String(id);
      const inherited = !directCartridgeHold && Boolean(pick(hold, "recovery_point_id"));
      const releasable = active && directCartridgeHold && ["manual", "legal", "archive"].includes(kind);
      const origin = inherited ? '<em class="media-hold-origin">Dependency-propagated · system-managed</em>' : '<em class="media-hold-origin">Cartridge-level</em>';
      const releasedAt = pick(hold, "released_at");
      const lifecycle = releasedAt
        ? " · released " + esc(date(releasedAt)) + " by " + esc(label(pick(hold, "released_by_label") || "unknown operator"))
        : pick(hold, "expires_at") ? " · expires " + esc(date(pick(hold, "expires_at"))) : " · no expiry";
      const releaseReason = releasedAt && pick(hold, "release_reason")
        ? '<small>Release reason: ' + esc(pick(hold, "release_reason")) + "</small>"
        : "";
      return '<li><span class="media-hold-icon ' + (active ? "active" : "") + '" aria-hidden="true">' + (active ? "!" : "✓") + '</span><div><span><strong>' + esc(human(kind)) + " hold</strong>" + status(human(active ? "active" : holdState)) + '</span>' + origin + '<p>' + esc(label(pick(hold, "reason", "detail"))) + '</p><small>Created ' + esc(date(pick(hold, "created_at"))) + " by " + esc(label(pick(hold, "created_by_label", "actor"))) + lifecycle + (inherited ? " · recovery point " + esc(label(pick(hold, "recovery_point_id"))) : "") + "</small>" + releaseReason + "</div>" + (releasable ? '<button class="button button-small button-quiet" type="button" data-action="release-media-hold" data-media-id="' + esc(id) + '" data-hold-id="' + esc(recordId(hold)) + '">Release</button>' : "") + "</li>";
    }).join("");
    return '<section class="media-dossier-section"><div class="media-section-head"><div><span class="media-section-kicker">Retention control</span><h3>Holds</h3>' + (partial ? '<p>' + holds.length + ' records shown; this list is partial.</p>' : "") + '</div><button class="button button-small" type="button" data-action="add-media-hold" data-id="' + esc(id) + '">Add hold</button></div><ul class="media-hold-list">' + (rows || '<li class="media-inline-empty">No manual, legal, or archive holds are recorded.</li>') + "</ul></section>";
  }

  function renderMediaProtection(parts) {
    const points = uniqueByIdentity(parts.recoveryPoints);
    const pointsPartial = pick(parts.truncation, "recovery_points") === true || pick(parts.truncation, "dependent_recovery_points") === true;
    const volumesPartial = pick(parts.truncation, "volumes") === true;
    const pointRows = points.map((point) => '<li><span class="media-recovery-symbol" aria-hidden="true">↶</span><div><span><strong>' + esc(label(pick(point, "dataset_name", "source", "name", "id"))) + "</strong>" + status(human(pick(point, "status", "state") || "retained")) + '</span><p>' + esc(date(pick(point, "recovery_time", "created_at"))) + " · " + esc(label(pick(point, "dependency_kind", "representation", "level", "dependency") || "Recovery dependency")) + '</p><code>' + esc(label(pick(point, "manifest_digest", "id"))) + "</code></div></li>").join("");
    const volumeRows = parts.volumes.map((volume) => {
      const firstRecord = pick(volume, "first_record");
      const lastRecord = pick(volume, "last_record");
      const recordRange = firstRecord ? firstRecord + (lastRecord ? " – " + lastRecord : " onward") : "Not reported";
      return '<tr><td><strong>' + esc(label(pick(volume, "name", "volume_name", "label", "engine_record_id", "id"))) + '</strong><small>Volume order ' + esc(label(pick(volume, "volume_order"))) + '</small></td><td>' + esc(bytes(pick(volume, "encoded_bytes", "logical_bytes", "bytes", "size"))) + '</td><td class="mono">' + esc(recordRange) + '</td><td>' + status(human(pick(volume, "finalized") === false ? "open" : pick(volume, "status", "state") || "finalized")) + "</td></tr>";
    }).join("");
    return '<section class="media-dossier-section"><div class="media-section-head"><div><span class="media-section-kicker">Protected content</span><h3>Recovery dependencies</h3></div><span>' + points.length + (pointsPartial ? " shown · partial" : " affected") + "</span></div>" + (pointRows ? '<ul class="media-recovery-list">' + pointRows + "</ul>" : '<div class="media-inline-empty">No recovery-point dependency was returned.</div>') + (volumeRows ? '<div class="media-subsection"><h4>Recorded volumes' + (volumesPartial ? " · " + parts.volumes.length + " shown · partial" : "") + '</h4><div class="table-scroll"><table class="data-table media-volume-table"><thead><tr><th>Volume / engine record</th><th>Encoded</th><th>Record range</th><th>State</th></tr></thead><tbody>' + volumeRows + "</tbody></table></div></div>" : "") + "</section>";
  }

  function renderMediaVerification(parts) {
    const checks = parts.verifications.slice().sort((left, right) => new Date(pick(right, "completed_at", "created_at") || 0) - new Date(pick(left, "completed_at", "created_at") || 0));
    const rows = checks.map((check) => '<li><span>' + status(human(pick(check, "outcome", "status", "state") || "unknown")) + '</span><div><strong>' + esc(label(pick(check, "kind", "method", "verification_type") || "Media verification")) + '</strong><p>Recovery point ' + esc(label(pick(check, "recovery_point_id"))) + " · drive " + esc(label(pick(check, "drive_stable_id", "drive_id"))) + '</p></div><time>' + esc(date(pick(check, "finished_at", "completed_at", "created_at", "started_at"))) + "</time></li>").join("");
    return '<section class="media-dossier-section"><div class="media-section-head"><div><span class="media-section-kicker">Assurance</span><h3>Verification history</h3></div></div><ul class="media-verification-list">' + (rows || '<li class="media-inline-empty">No verification result is recorded for this cartridge.</li>') + "</ul></section>";
  }

  function renderMediaHistory(parts) {
    const events = uniqueByIdentity(parts.events).sort((left, right) => new Date(pick(right, "occurred_at", "created_at", "updated_at") || 0) - new Date(pick(left, "occurred_at", "created_at", "updated_at") || 0));
    const rows = events.map((event) => {
      const evidence = objectValue(event, "evidence", "details");
      const custody = [pick(event, "source_location_name"), pick(event, "destination_location_name", "destination_label")].filter(Boolean).join(" → ");
      const detail = [pick(event, "note", "detail", "message", "reason", "result") || pick(evidence, "detail", "path", "reason"), custody].filter(Boolean).join(" · ");
      return '<li><time>' + esc(date(pick(event, "occurred_at", "created_at", "updated_at"))) + '</time><span class="media-event-dot" aria-hidden="true"></span><div><strong>' + esc(human(pick(event, "event_type", "operation_kind", "operation_type", "action", "kind") || "Recorded event")) + '</strong><p>' + esc(label(detail)) + '</p><small>' + esc(label(pick(event, "actor_label", "actor", "created_by_label", "created_by", "source") || "TapeScale")) + "</small></div></li>";
    }).join("");
    return '<section class="media-dossier-section"><div class="media-section-head"><div><span class="media-section-kicker">Chain of evidence</span><h3>Cartridge history</h3></div></div><ol class="media-history">' + (rows || '<li class="media-inline-empty">No custody or audit history was returned.</li>') + "</ol></section>";
  }

  function renderMediaDetail(summary) {
    if (!summary) return '<section class="panel media-dossier media-dossier-empty"><span aria-hidden="true">▣</span><h2>Select a cartridge</h2><p>Choose an inventory record to inspect its protection, retention, verification, and custody evidence.</p></section>';
    const id = recordId(summary);
    const detail = mediaDetail(id);
    const detailError = state.errors["mediaDetail:" + id];
    if (!detail && state.mediaDetailLoading.has(id)) return '<section class="panel media-dossier"><div class="media-dossier-loading"><span></span><span></span><span></span></div></section>';
    if (!detail && detailError) return '<section class="panel media-dossier media-dossier-empty"><span aria-hidden="true">!</span><h2>Could not load cartridge dossier</h2><p>' + esc(errorMessage(detailError)) + '</p><button class="button" type="button" data-action="retry-media-detail" data-id="' + esc(id) + '">Retry</button></section>';
    if (!detail) return '<section class="panel media-dossier media-dossier-empty"><span aria-hidden="true">…</span><h2>Loading cartridge dossier</h2><p>Requesting the retained media record.</p></section>';
    const parts = mediaDetailParts(summary, detail);
    const cartridge = parts.cartridge;
    const poolName = pick(parts.pool, "name") || mediaPoolName(cartridge);
    const locationName = pick(parts.location, "name") || mediaLocationName(cartridge);
    const stateValue = mediaOperationalState(cartridge);
    const version = mediaStateVersion(parts);
    const reportedActiveHolds = pick(cartridge, "active_holds", "hold_count");
    const activeHolds = reportedActiveHolds == null
      ? parts.holds.filter((hold) => pick(hold, "active") != null ? pick(hold, "active") === true : !pick(hold, "released_at") && !["released", "expired", "inactive"].includes(String(pick(hold, "state", "status") || "active").toLowerCase())).length
      : count(reportedActiveHolds);
    const hasReportedProtectionCounts = pick(cartridge, "retained_recovery_points", "retained_recovery_point_count") != null || pick(cartridge, "dependent_recovery_points", "dependent_recovery_point_count") != null;
    const protectedRecoveryPoints = hasReportedProtectionCounts ? mediaRecoveryPointCount(cartridge) : uniqueByIdentity(parts.recoveryPoints).length;
    const reportedVolumes = pick(cartridge, "content_volume_count");
    const recordedVolumes = reportedVolumes == null ? parts.volumes.length : count(reportedVolumes);
    const generation = pick(cartridge, "media_generation", "generation");
    const latestVerification = objectValue(cartridge, "latest_verification");
    const catalogReconciled = pick(cartridge, "catalog_reconciled", "catalogReconciled");
    const reuseAssessment = mediaReuseAssessment(cartridge);
    const latestVerificationAt = pick(cartridge, "latest_verification_at") || pick(latestVerification, "occurred_at", "finished_at", "completed_at", "created_at");
    const latestVerificationOutcome = pick(cartridge, "latest_verification_outcome") || pick(latestVerification, "outcome", "status");
    const latestVerificationText = latestVerificationAt
      ? (latestVerificationOutcome ? human(latestVerificationOutcome) + " · " : "") + date(latestVerificationAt)
      : "Not reported";
    const truncatedSections = Object.entries(parts.truncation).filter(([, truncated]) => truncated === true).map(([name]) => human(name));
    const truncationWarning = truncatedSections.length
      ? '<div class="notice warning media-truncation-warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>This is a bounded dossier</strong><span>Additional records exist in: ' + esc(truncatedSections.join(", ")) + ". Those sections are partial; do not infer that an omitted hold, dependency, verification, or event is absent.</span></div></div>"
      : "";
    const preparedScratchContext = stateValue === "prepared_scratch" && String(pick(cartridge, "identity_status") || "unknown").toLowerCase() === "unknown" && !pick(cartridge, "on_tape_identity")
      ? '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Automatic tape ID is missing</strong><span>This blank or legacy tape predates automatic identification. Prepare it once to erase it, write a TapeScale ID, and verify that the drive can read the ID back. After that, TapeScale identifies it automatically whenever it is loaded.</span></div></div>'
      : "";
    const hero = '<header class="media-dossier-hero"><div class="media-dossier-identity"><span class="media-hero-tape" aria-hidden="true"><i></i><i></i></span><div><span class="media-section-kicker">Cartridge dossier · state v' + version + '</span><div class="media-dossier-title"><h2>' + esc(label(mediaName(cartridge))) + "</h2>" + status(human(stateValue)) + '</div><p>' + esc(label(pick(cartridge, "barcode"))) + " · " + esc(generation ? "LTO-" + generation : pick(cartridge, "media_format", "format")) + " · " + esc(locationName) + '</p></div></div><div class="media-dossier-actions"><button class="button button-quiet" type="button" data-action="assign-media-pool" data-id="' + esc(id) + '">Assign pool</button><button class="button button-quiet" type="button" data-action="add-media-hold" data-id="' + esc(id) + '">Add hold</button><button class="button button-primary" type="button" data-action="open-media-reuse" data-id="' + esc(id) + '">Evaluate reuse</button></div></header>';
    const ribbon = '<div class="media-protection-ribbon"><span><strong>' + activeHolds + '</strong> active hold' + (activeHolds === 1 ? "" : "s") + '</span><span><strong>' + protectedRecoveryPoints + '</strong> protected recovery point' + (protectedRecoveryPoints === 1 ? "" : "s") + '</span><span><strong>' + recordedVolumes + '</strong> recorded volume' + (recordedVolumes === 1 ? "" : "s") + '</span><span><strong>' + (pick(parts.protection, "indefinite") === true || pick(parts.pool, "indefinite_retention") === true ? "Indefinite" : "Policy") + '</strong> retention</span></div>';
    const facts = mediaDetailFact("Internal label", mediaName(cartridge), true) +
      mediaDetailFact("Barcode", pick(cartridge, "barcode"), true) +
      mediaDetailFact("On-tape identity", pick(cartridge, "on_tape_identity") || "Not observed", true) +
      mediaDetailFact("Identity status", human(pick(cartridge, "identity_status") || "unknown")) +
      mediaDetailFact("Health", human(pick(cartridge, "health_status", "health") || "unknown")) +
      mediaDetailFact("Destructive reuse gate", reuseAssessment) +
      mediaDetailFact("Catalog reconciled", catalogReconciled == null ? "Not reported" : catalogReconciled ? "Yes" : "No") +
      mediaDetailFact("Dependency graph", pick(cartridge, "dependency_graph_truncated") == null ? "Not reported" : pick(cartridge, "dependency_graph_truncated") === true ? "Truncated — review required" : "Complete within catalog") +
      mediaDetailFact("Reserved by", pick(cartridge, "reserved_by") || "Not reserved") +
      mediaDetailFact("Format", pick(cartridge, "media_format", "format")) +
      mediaDetailFact("Generation", generation ? "LTO-" + generation : null) +
      mediaDetailFact("WORM", pick(cartridge, "worm") === true ? "Yes" : "No") +
      mediaDetailFact("Pool", poolName) +
      mediaDetailFact("Pool purpose", human(pick(parts.pool, "purpose") || "unknown")) +
      mediaDetailFact("Confirmed location", locationName) +
      mediaDetailFact("Location type", human(pick(parts.location, "kind") || pick(cartridge, "confirmed_location_kind", "location_kind") || "unknown")) +
      mediaDetailFact("Content recorded", pick(cartridge, "has_content") === true ? "Yes" : pick(cartridge, "has_content") === false ? "No" : null) +
      mediaDetailFact("Latest verification", latestVerificationText) +
      mediaDetailFact("State version", "v" + version, true);
    const identitySection = '<section class="media-dossier-section"><div class="media-section-head"><div><span class="media-section-kicker">Registered identity</span><h3>Identity, location, and retention</h3></div></div><div class="media-facts-grid">' + facts + "</div></section>";
    return '<article class="panel media-dossier">' + hero + ribbon + preparedScratchContext + truncationWarning + identitySection + renderMediaReuseEvaluation(id) + renderMediaHolds(id, parts) + renderMediaProtection(parts) + renderMediaVerification(parts) + renderMediaHistory(parts) + "</article>";
  }

  function renderMedia() {
    const inventory = orderedMedia();
    const selected = selectedMedia();
    const initialize = '<button class="button button-danger" type="button" data-action="initialize-tape"' + (selected ? ' data-media-id="' + esc(recordId(selected)) + '"' : "") + '>Prepare tape</button>';
    const add = '<button class="button button-quiet" type="button" data-action="add-media">Register cartridge</button>';
    const createPool = '<button class="button button-quiet" type="button" data-action="create-media-pool">Create pool</button>';
    let html = pageHead("Media Control Center", "Operational cartridge inventory, retention controls, and read-only reuse decisions.", refreshButton() + createPool + add + initialize) + noticeFor("media") + noticeFor("mediaPools");
    if (!inventory.length) return html + renderMediaPools() + empty("No cartridges", state.errors.media ? "Cartridge inventory could not be loaded." : "Register a cartridge to begin building the operational inventory.", add);
    const protectedCount = inventory.filter((item) => pick(item, "dependency_graph_truncated") === true || mediaRecoveryPointCount(item) > 0 || count(pick(item, "indefinite_archive_claims", "indefinite_claims")) > 0 || mediaOperationalState(item) === "protected").length;
    const heldCount = inventory.reduce((total, item) => total + count(pick(item, "active_holds", "hold_count")), 0);
    const attentionCount = inventory.filter(mediaAttentionRequired).length;
    html += '<section class="panel metric-strip media-metrics"><div class="metric"><span>Total cartridges</span><strong>' + inventory.length + '</strong></div><div class="metric"><span>Recovery protected</span><strong>' + protectedCount + '</strong></div><div class="metric"><span>Active holds</span><strong>' + heldCount + '</strong></div><div class="metric"><span>Needs attention</span><strong>' + attentionCount + "</strong></div></section>";
    html += renderMediaPools();
    html += '<div class="media-control-layout section">' + renderMediaCatalog(inventory, selected && recordId(selected)) + renderMediaDetail(selected) + "</div>";
    return html;
  }

  function recoveryPointState(point) {
    return String(pick(point, "status", "state", "verification") || "unknown").toLowerCase();
  }

  function recoveryPointRepresentation(point) {
    return String(pick(point, "representation", "kind", "mode") || "unknown").toLowerCase();
  }

  function recoveryPointMediaLabels(point) {
    const labels = pick(point, "media_labels", "tape_labels", "cartridges");
    return Array.isArray(labels) ? labels.filter(Boolean).map(String) : [];
  }

  function recoveryPointRouteId() {
    const parts = location.hash.slice(1).split("/");
    if (parts[0] !== "restore" || !parts[1]) return null;
    try {
      return decodeURIComponent(parts.slice(1).join("/"));
    } catch (_) {
      return null;
    }
  }

  function orderedRecoveryPoints() {
    return state.data.recoveryPoints.slice().sort((left, right) => {
      const timeDifference = new Date(pick(right, "recovery_time", "created_at") || 0) - new Date(pick(left, "recovery_time", "created_at") || 0);
      return timeDifference || recordId(right).localeCompare(recordId(left));
    });
  }

  function selectedRecoveryPoint() {
    const points = orderedRecoveryPoints();
    const requestedId = recoveryPointRouteId() || state.selectedRecoveryPointId;
    const selected = requestedId && points.find((point) => recordId(point) === requestedId);
    const point = selected || points[0] || null;
    if (point) state.selectedRecoveryPointId = recordId(point);
    return point;
  }

  function recoveryPointDetail(id) {
    return id ? state.data.recoveryPointDetails[id] || null : null;
  }

  async function loadRecoveryPointDetail(id, force) {
    if (!id || state.recoveryPointDetailLoading.has(id) || (!force && recoveryPointDetail(id))) return;
    const errorKey = "recoveryPoint:" + id;
    state.recoveryPointDetailLoading.add(id);
    delete state.errors[errorKey];
    try {
      const detail = await request(endpoints.recoveryPoints + "/" + encodeURIComponent(id));
      state.data.recoveryPointDetails[id] = detail && typeof detail === "object" ? detail : {};
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    } finally {
      state.recoveryPointDetailLoading.delete(id);
    }
    if (state.route === "restore" && recordId(selectedRecoveryPoint()) === id) render();
  }

  async function selectRecoveryPoint(id) {
    if (!id) return;
    state.selectedRecoveryPointId = id;
    const targetHash = "#restore/" + encodeURIComponent(id);
    if (location.hash !== targetHash) location.hash = targetHash;
    else render();
    await loadRecoveryPointDetail(id);
  }

  async function browseBackupFiles(id) {
    if (!id) return;
    await selectRecoveryPoint(id);
    await openRecoveryPointFiles(id);
  }

  function restoreRehearsalState(rehearsal) {
    return String(pick(rehearsal, "state", "status") || "queued").toLowerCase();
  }

  function restoreRehearsalActive(rehearsal) {
    return !RECOVERY_TERMINAL_STATES.has(restoreRehearsalState(rehearsal));
  }

  function restoreRehearsalPointId(rehearsal) {
    return String(pick(rehearsal, "recovery_point_id", "recoveryPointId") || "");
  }

  function restoreRehearsalsForPoint(pointId) {
    return state.data.restoreRehearsals
      .filter((rehearsal) => restoreRehearsalPointId(rehearsal) === pointId)
      .sort((left, right) => new Date(pick(right, "created_at", "started_at") || 0) - new Date(pick(left, "created_at", "started_at") || 0));
  }

  function selectedRestoreRehearsal() {
    const point = selectedRecoveryPoint();
    const runs = restoreRehearsalsForPoint(recordId(point));
    const selected = state.selectedRestoreRehearsalId && runs.find((run) => recordId(run) === state.selectedRestoreRehearsalId);
    const run = selected || runs[0] || null;
    if (run) state.selectedRestoreRehearsalId = recordId(run);
    return run;
  }

  async function loadRestoreRehearsalDetail(id, force) {
    if (!id || state.restoreRehearsalDetailLoading.has(id) || (!force && state.data.restoreRehearsalDetails[id])) return;
    const errorKey = "restoreRehearsal:" + id;
    state.restoreRehearsalDetailLoading.add(id);
    delete state.errors[errorKey];
    try {
      const detail = await request(endpoints.restoreRehearsals + "/" + encodeURIComponent(id));
      state.data.restoreRehearsalDetails[id] = detail && typeof detail === "object" ? detail : {};
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    } finally {
      state.restoreRehearsalDetailLoading.delete(id);
    }
    if (state.route === "restore" && recordId(selectedRestoreRehearsal()) === id) render();
  }

  async function selectRestoreRehearsal(id) {
    if (!id) return;
    state.selectedRestoreRehearsalId = id;
    await loadRestoreRehearsalDetail(id);
    render();
  }

  function recoveryPointMatches(point) {
    const query = state.recoveryPointQuery.trim().toLowerCase();
    const pointState = recoveryPointState(point);
    const representation = recoveryPointRepresentation(point);
    if (state.recoveryPointStatus !== "all" && pointState !== state.recoveryPointStatus) return false;
    if (state.recoveryPointRepresentation !== "all" && representation !== state.recoveryPointRepresentation) return false;
    if (!query) return true;
    const searchable = [
      recordId(point),
      pick(point, "dataset_name", "source", "dataset", "logical_root"),
      pick(point, "level"),
      representation,
      pointState,
      pick(point, "manifest_digest"),
      ...recoveryPointMediaLabels(point)
    ].filter(Boolean).join(" ").toLowerCase();
    return searchable.includes(query);
  }

  function applyRecoveryPointFilters() {
    const catalog = document.querySelector("#recovery-vault-catalog");
    if (!catalog) return;
    let visible = 0;
    catalog.querySelectorAll(".vault-point").forEach((button) => {
      const matchesQuery = !state.recoveryPointQuery.trim() || String(button.dataset.search || "").includes(state.recoveryPointQuery.trim().toLowerCase());
      const matchesStatus = state.recoveryPointStatus === "all" || button.dataset.status === state.recoveryPointStatus;
      const matchesRepresentation = state.recoveryPointRepresentation === "all" || button.dataset.representation === state.recoveryPointRepresentation;
      button.hidden = !(matchesQuery && matchesStatus && matchesRepresentation);
      if (!button.hidden) visible += 1;
    });
    const countNode = document.querySelector("#vault-filter-count");
    if (countNode) countNode.textContent = visible + " of " + state.data.recoveryPoints.length + " recovery point" + (state.data.recoveryPoints.length === 1 ? "" : "s");
    const emptyNode = document.querySelector("#vault-filter-empty");
    if (emptyNode) emptyNode.hidden = visible !== 0;
  }

  function recoveryPointLogicalBytes(point) {
    const coverage = point && point.coverage && typeof point.coverage === "object" ? point.coverage : {};
    return pick(point, "logical_bytes", "source_bytes") ?? pick(coverage, "logical_bytes", "source_bytes", "bytes");
  }

  function recoveryPointVolumes(detail, point) {
    const volumes = detail ? list(detail, "volumes") : [];
    if (volumes.length) {
      return volumes.slice().sort((left, right) => Number(pick(left, "volume_order", "order") || 0) - Number(pick(right, "volume_order", "order") || 0));
    }
    return recoveryPointMediaLabels(point).map((mediaLabel, index) => ({ volume_order: index + 1, media_label: mediaLabel }));
  }

  function volumeCartridge(volume) {
    return volume && volume.cartridge && typeof volume.cartridge === "object" ? volume.cartridge : {};
  }

  function volumeLabel(volume) {
    const cartridge = volumeCartridge(volume);
    return pick(volume, "media_label", "cartridge_label", "expected_cartridge_label", "expected_volume_label", "internal_label", "barcode") || pick(cartridge, "internal_label", "label", "barcode", "id") || "Unidentified cartridge";
  }

  function renderRecoveryPointCatalog(points, selected) {
    const statuses = Array.from(new Set(points.map(recoveryPointState))).sort();
    const representations = Array.from(new Set(points.map(recoveryPointRepresentation))).sort();
    const statusOptions = ['<option value="all">All states</option>'].concat(statuses.map((value) => '<option value="' + esc(value) + '"' + (state.recoveryPointStatus === value ? " selected" : "") + ">" + esc(human(value)) + "</option>"));
    const representationOptions = ['<option value="all">All formats</option>'].concat(representations.map((value) => '<option value="' + esc(value) + '"' + (state.recoveryPointRepresentation === value ? " selected" : "") + ">" + esc(human(value)) + "</option>"));
    const visibleCount = points.filter(recoveryPointMatches).length;
    const cards = points.map((point) => {
      const id = recordId(point);
      const pointState = recoveryPointState(point);
      const representation = recoveryPointRepresentation(point);
      const media = recoveryPointMediaLabels(point);
      const search = [id, pick(point, "dataset_name", "source", "dataset"), pick(point, "level"), representation, pointState, pick(point, "manifest_digest"), ...media].filter(Boolean).join(" ").toLowerCase();
      const hidden = recoveryPointMatches(point) ? "" : " hidden";
      return '<button class="vault-point' + (selected && id === recordId(selected) ? " active" : "") + '" type="button" data-action="select-recovery-point" data-id="' + esc(id) + '" data-status="' + esc(pointState) + '" data-representation="' + esc(representation) + '" data-search="' + esc(search) + '"' + hidden + '><span class="vault-point-head"><strong>' + esc(label(pick(point, "dataset_name", "source", "dataset"))) + '</strong>' + status(pointState) + '</span><span class="vault-point-meta">' + esc(human(pick(point, "level") || "unknown")) + " · " + esc(human(representation)) + " · " + esc(date(pick(point, "recovery_time", "created_at"))) + '</span><span class="vault-point-media">' + (media.length ? esc(media.join(" → ")) : "No media recorded") + '</span><code>' + esc(id) + "</code></button>";
    }).join("");
    return '<aside class="panel vault-catalog" id="recovery-vault-catalog"><div class="panel-head"><div><h2>Recovery catalog</h2><p id="vault-filter-count">' + visibleCount + " of " + points.length + " recovery point" + (points.length === 1 ? "" : "s") + '</p></div></div><div class="vault-catalog-tools"><label class="search-field"><span class="sr-only">Search recovery points</span><input id="vault-search" type="search" value="' + esc(state.recoveryPointQuery) + '" placeholder="Dataset, tape, manifest…" autocomplete="off"></label><div class="vault-filter-row"><select class="select compact" id="vault-status-filter" aria-label="Filter by recovery state">' + statusOptions.join("") + '</select><select class="select compact" id="vault-representation-filter" aria-label="Filter by representation">' + representationOptions.join("") + '</select></div></div><div class="vault-point-list">' + cards + '<div class="vault-filter-empty" id="vault-filter-empty"' + (visibleCount ? " hidden" : "") + '><strong>No matching recovery points</strong><span>Clear the search or choose another filter.</span></div></div></aside>';
  }

  function evidenceOutcome(verifications, kind) {
    const match = verifications.find((item) => String(pick(item, "kind", "verification_kind") || "").toLowerCase() === kind);
    return match ? String(pick(match, "outcome", "status", "state") || "unknown") : "not recorded";
  }

  function renderVaultProof(name, value, detail) {
    const normalized = String(value || "unknown").toLowerCase();
    const symbol = ["passed", "verified", "ready", "finalized"].includes(normalized) ? "✓" : ["failed", "blocked", "missing"].includes(normalized) ? "!" : "·";
    return '<div class="vault-proof ' + esc(normalized.replace(/[^a-z]+/g, "-")) + '"><span class="vault-proof-icon" aria-hidden="true">' + symbol + '</span><div><small>' + esc(name) + '</small><strong>' + esc(human(value || "unknown")) + '</strong><span>' + esc(detail) + "</span></div></div>";
  }

  function renderRecoveryVolumes(volumes) {
    if (!volumes.length) return '<div class="vault-section-empty">No volume map is recorded for this recovery point.</div>';
    return '<ol class="vault-volume-list">' + volumes.map((volume, index) => {
      const cartridge = volumeCartridge(volume);
      const order = Number(pick(volume, "volume_order", "order") || index + 1);
      const finalized = pick(volume, "finalized");
      const recordStart = pick(volume, "first_record", "record_start");
      const recordEnd = pick(volume, "last_record", "record_end");
      const location = pick(volume, "location_name", "confirmed_location", "location") || pick(cartridge, "location_name", "confirmed_location", "location");
      const available = pick(volume, "available");
      const compatibleDrives = pick(volume, "compatible_qualified_drives", "compatible_drives");
      const driveText = Array.isArray(compatibleDrives) && compatibleDrives.length
        ? compatibleDrives.map((drive) => typeof drive === "object" ? pick(drive, "stable_id", "name", "id") : drive).filter(Boolean).join(", ")
        : "No qualified drive reported";
      return '<li><span class="vault-volume-order">' + order + '</span><div class="vault-volume-main"><div class="vault-volume-title"><strong>' + esc(volumeLabel(volume)) + '</strong><span class="vault-volume-statuses">' + status(available === true ? "available" : available === false ? "unavailable" : "availability unknown") + status(finalized === true ? "finalized" : finalized === false ? "not finalized" : "recorded") + '</span></div><div class="vault-volume-facts"><span><small>Record span</small><strong>' + esc(recordStart || recordEnd ? label(recordStart) + " → " + label(recordEnd) : "Not reported") + '</strong></span><span><small>Encoded</small><strong>' + esc(bytes(pick(volume, "encoded_bytes", "bytes"))) + '</strong></span><span><small>Location</small><strong>' + esc(label(location)) + '</strong></span><span><small>Qualified reader</small><strong class="mono">' + esc(driveText) + '</strong></span><span><small>Engine record</small><strong class="mono">' + esc(label(pick(volume, "engine_record_id", "engine_volume_id"))) + "</strong></span></div></div></li>";
    }).join("") + "</ol>";
  }

  function conciseEvidence(value) {
    if (value == null || value === "") return "No detail reported";
    if (typeof value !== "object") return String(value);
    const preferred = pick(value, "detail", "message", "manifest_digest", "sha256", "bytes_read", "files_compared", "result");
    if (preferred !== null) return String(preferred);
    const text = JSON.stringify(value);
    return text.length > 260 ? text.slice(0, 257) + "…" : text;
  }

  function renderRecoveryVerifications(verifications) {
    if (!verifications.length) return '<div class="vault-section-empty">No verification evidence is recorded.</div>';
    return '<div class="vault-verification-grid">' + verifications.map((item) => {
      const media = pick(item, "media_labels", "tape_labels");
      const mediaText = Array.isArray(media) ? media.join(" → ") : label(pick(item, "media_label"));
      return '<article class="vault-verification"><div class="vault-verification-head"><div><small>' + esc(date(pick(item, "finished_at", "started_at"))) + '</small><h4>' + esc(human(pick(item, "kind", "verification_kind") || "verification")) + '</h4></div>' + status(pick(item, "outcome", "status", "state")) + '</div><dl><dt>Drive</dt><dd class="mono">' + esc(label(pick(item, "drive_stable_id", "drive_id"))) + '</dd><dt>Media</dt><dd>' + esc(mediaText) + '</dd><dt>Evidence</dt><dd>' + esc(conciseEvidence(pick(item, "evidence", "detail"))) + "</dd></dl></article>";
    }).join("") + "</div>";
  }

  function renderDependencyList(items, emptyMessage) {
    if (!items.length) return '<div class="vault-section-empty compact">' + esc(emptyMessage) + "</div>";
    return '<ul class="vault-contract-list">' + items.map((item) => {
      const title = pick(item, "dataset_name", "depends_on_id", "recovery_point_id", "kind", "id") || "Recorded item";
      const detail = pick(item, "dependency_kind", "reason", "status", "expires_at") || conciseEvidence(item);
      return '<li><strong>' + esc(title) + '</strong><span>' + esc(detail) + "</span></li>";
    }).join("") + "</ul>";
  }

  function renderRecoveryArtifacts(artifacts) {
    if (!artifacts.length) return '<div class="vault-section-empty compact">No retained artifact metadata was returned.</div>';
    return '<ul class="vault-artifact-list">' + artifacts.map((artifact) => '<li><div><strong>' + esc(human(pick(artifact, "artifact_kind", "kind") || "artifact")) + '</strong><span>' + esc(pick(artifact, "size_bytes") == null ? "Retained evidence" : bytes(pick(artifact, "size_bytes"))) + '</span></div><code>' + esc(label(pick(artifact, "sha256", "digest"))) + "</code></li>").join("") + "</ul>";
  }

  function renderOrigin(origin, point) {
    const facts = [
      ["Product run", pick(origin, "job_run_id", "run_id") || pick(point, "run_id")],
      ["Physical exercise", pick(origin, "single_tape_data_run_id", "recovery_exercise_id", "exercise_id")],
      ["Correlation", pick(origin, "correlation_id")],
      ["Engine job", pick(origin, "engine_job_id", "bacula_job_id")],
      ["Engine", pick(origin, "engine_name")],
      ["Adapter", pick(origin, "adapter_version")]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "");
    if (!facts.length) return '<div class="vault-section-empty compact">No originating-run metadata was returned.</div>';
    return '<dl class="vault-facts compact">' + facts.map(([name, value]) => "<dt>" + esc(name) + '</dt><dd class="mono">' + esc(value) + "</dd>").join("") + "</dl>";
  }

  function renderRecoveryEventsForVault(events) {
    if (!events.length) return "";
    return '<details class="vault-events"><summary>Append-only run activity <span>' + events.length + ' events</span></summary><ol>' + events.map((event) => {
      const evidence = event && event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      return '<li><time>' + esc(date(pick(event, "occurred_at", "created_at"))) + '</time><div><strong>' + esc(human(pick(event, "event_type", "to_state", "phase") || "event")) + '</strong><span>' + esc(conciseEvidence(pick(evidence, "detail", "message") || evidence)) + "</span></div></li>";
    }).join("") + "</ol></details>";
  }

  function retainedRestorePath(value) {
    const path = String(value || "");
    const segments = path.split("/");
    if (!path || path.startsWith("/") || segments.some((segment) => !segment || segment === "." || segment === "..")) return "";
    return path;
  }

  function recoveryRestoreSelection(pointId) {
    const paths = state.recoveryRestoreSelections[pointId];
    return Array.isArray(paths) ? paths : [];
  }

  function recoveryFileSelectionCapabilities(pointId, payload) {
    const cached = state.recoveryFileBrowserCapabilities[pointId] || {};
    const source = payload && typeof payload === "object" ? payload : {};
    const advertised = source.selection_capabilities && typeof source.selection_capabilities === "object"
      ? source.selection_capabilities
      : cached.selection_capabilities || {};
    const maximum = Number(pick(advertised, "maximum_paths"));
    return {
      supported: Object.prototype.hasOwnProperty.call(source, "path_selective_restore_supported")
        ? source.path_selective_restore_supported === true
        : cached.path_selective_restore_supported === true,
      maximumPaths: Number.isInteger(maximum) && maximum > 0 ? maximum : 256,
      recursiveDirectories: pick(advertised, "recursive_directories") === true
    };
  }

  function recoveryRestorePathRelation(pointId, path) {
    const exactPath = retainedRestorePath(path);
    const selections = recoveryRestoreSelection(pointId);
    if (selections.includes(exactPath)) return "selected";
    return selections.some((selected) => exactPath.startsWith(selected + "/")) ? "included" : "unselected";
  }

  function toggleRecoveryRestorePath(pointId, path) {
    const exactPath = retainedRestorePath(path);
    if (!pointId || !exactPath) return;
    const capabilities = recoveryFileSelectionCapabilities(pointId);
    if (!capabilities.supported) return;
    const current = recoveryRestoreSelection(pointId);
    const relation = recoveryRestorePathRelation(pointId, exactPath);
    if (relation === "included") return;
    let next = relation === "selected"
      ? current.filter((selected) => selected !== exactPath)
      : current.filter((selected) => !selected.startsWith(exactPath + "/")).concat(exactPath);
    next = Array.from(new Set(next)).sort((left, right) => left.localeCompare(right));
    if (next.length > capabilities.maximumPaths) {
      toast("Selection limit reached", "Choose a parent folder or clear another path. This recovery point accepts at most " + capabilities.maximumPaths + " selected paths per restore plan.");
      return;
    }
    state.recoveryRestoreSelections[pointId] = next;
    render();
    live.textContent = relation === "selected"
      ? exactPath + " removed from the restore selection. " + next.length + " paths remain selected."
      : exactPath + " selected for restore. " + next.length + " paths are selected.";
    window.requestAnimationFrame(() => {
      const control = document.querySelector('[data-action="toggle-recovery-restore-path"][data-id="' + CSS.escape(pointId) + '"][data-path="' + CSS.escape(exactPath) + '"]');
      if (control) control.focus();
    });
  }

  function clearRecoveryRestoreSelection(pointId) {
    if (!pointId) return;
    state.recoveryRestoreSelections[pointId] = [];
    render();
    live.textContent = "Restore selection cleared. No retained paths are selected.";
  }

  function recoveryRestoreSelectionContract(pointId) {
    const paths = recoveryRestoreSelection(pointId).slice();
    return paths.length ? { kind: "selected_paths", paths } : { kind: "complete_point", paths: [] };
  }

  function renderRecoveryRestoreSelectionTray(pointId, capabilities, truncated) {
    if (!capabilities.supported) return "";
    const paths = recoveryRestoreSelection(pointId);
    const shown = paths.slice(0, 5);
    const pathList = shown.length
      ? '<ul class="recovery-selection-paths" aria-label="Selected restore paths">' + shown.map((path) => '<li><code>' + esc(path) + "</code></li>").join("") + (paths.length > shown.length ? '<li class="more">+' + esc(paths.length - shown.length) + " more</li>" : "") + "</ul>"
      : '<p class="recovery-selection-empty">Choose files or folders above. Nothing is selected yet.</p>';
    const partial = truncated
      ? '<p class="recovery-selection-partial"><span aria-hidden="true">!</span> Selecting a folder includes all descendants, including entries not shown in this partial directory view.</p>'
      : "";
    return '<aside class="recovery-selection-tray" aria-label="Restore selection"><div class="recovery-selection-summary" aria-live="polite"><span>Restore selection</span><strong>' + esc(paths.length) + " path" + (paths.length === 1 ? "" : "s") + ' selected</strong><small>' + (capabilities.recursiveDirectories ? "Folders include everything beneath them." : "Use only the selectable paths offered by the server.") + " Maximum " + esc(capabilities.maximumPaths) + ".</small></div>" + pathList + partial + '<div class="recovery-selection-actions"><button class="button button-quiet button-small" type="button" data-action="clear-recovery-restore-selection" data-id="' + esc(pointId) + '"' + (paths.length ? "" : " disabled") + '>Clear</button><button class="button button-primary button-small" type="button" data-action="plan-selected-restore" data-id="' + esc(pointId) + '"' + (paths.length ? "" : " disabled") + ">Review selected restore</button></div></aside>";
  }

  function recoveryFileBreadcrumbs(pointId, path) {
    const segments = String(path || "").split("/").filter(Boolean);
    const crumbs = ['<button class="source-browser-crumb" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path=""><span aria-hidden="true">⌂</span><span>backup root</span></button>'];
    let accumulated = "";
    segments.forEach((segment) => {
      accumulated = sourceBrowserJoin(accumulated, segment);
      crumbs.push('<span class="source-browser-separator" aria-hidden="true">/</span><button class="source-browser-crumb" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path="' + esc(accumulated) + '">' + esc(segment) + "</button>");
    });
    return crumbs.join("");
  }

  function recoveryFileEntry(entry, currentPath, pointId, capabilities) {
    const kind = sourceBrowserEntryKind(entry);
    const name = String(pick(entry, "name", "display_name") || "Unnamed entry");
    const path = String(pick(entry, "path", "relative_path") || sourceBrowserJoin(currentPath, name));
    const modified = pick(entry, "modified_at", "mtime", "last_modified");
    const size = pick(entry, "size_bytes", "size");
    const linkTarget = pick(entry, "link_target", "target");
    const icon = kind === "directory" ? "▰" : kind === "symlink" ? "↗" : kind === "file" ? "▤" : "?";
    const facts = [kind === "directory" ? "Folder" : kind === "symlink" ? "Symbolic link" : kind === "file" ? "File" : "Unsupported object"];
    if (kind === "file" && size !== null && size !== undefined) facts.push(bytes(size));
    if (modified) facts.push(label(modified));
    if (kind === "symlink" && linkTarget) facts.push("→ " + linkTarget);
    const nameControl = kind === "directory"
      ? '<button class="source-browser-name" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path="' + esc(path) + '" aria-label="Open retained folder ' + esc(name) + '"><strong>' + esc(name) + "</strong><small>" + esc(facts.join(" · ")) + "</small></button>"
      : '<div class="source-browser-name"><strong>' + esc(name) + "</strong><small>" + esc(facts.join(" · ")) + "</small></div>";
    const selectable = capabilities.supported && entry && entry.selectable === true && Boolean(retainedRestorePath(path));
    const relation = selectable ? recoveryRestorePathRelation(pointId, path) : "unselected";
    const selectionLabel = kind === "directory" ? "Select folder " + name + " and everything inside it" : "Select " + name + " for restore";
    const selection = selectable
      ? '<label class="recovery-entry-selection' + (relation === "included" ? " inherited" : "") + '"><input type="checkbox" data-action="toggle-recovery-restore-path" data-id="' + esc(pointId) + '" data-path="' + esc(path) + '" aria-label="' + esc(relation === "included" ? name + " is already included by a selected parent folder" : selectionLabel) + '"' + (relation === "selected" || relation === "included" ? " checked" : "") + (relation === "included" ? " disabled" : "") + '><span>' + (relation === "included" ? "Included" : relation === "selected" ? "Selected" : "Select") + "</span></label>"
      : capabilities.supported ? '<span class="source-browser-entry-note">Not selectable</span>' : '<span class="source-browser-entry-note">Browse only</span>';
    const open = kind === "directory"
      ? '<button class="button button-quiet button-small" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path="' + esc(path) + '">Open</button>'
      : "";
    const action = selection + open;
    return '<div class="source-browser-entry ' + esc(kind) + '" role="listitem"><span class="source-browser-icon" aria-hidden="true">' + icon + '</span>' + nameControl + '<div class="source-browser-entry-action">' + action + "</div></div>";
  }

  async function loadRecoveryPointFiles(pointId, path, focusEntries) {
    if (!pointId) return;
    const requestedPath = String(path || "");
    const requestNumber = (state.recoveryFileBrowserRequests[pointId] || 0) + 1;
    state.recoveryFileBrowserRequests[pointId] = requestNumber;
    state.recoveryFileBrowserOpen.add(pointId);
    state.recoveryFileBrowserLoading.add(pointId);
    delete state.recoveryFileBrowserErrors[pointId];
    render();
    try {
      const query = requestedPath ? "?path=" + encodeURIComponent(requestedPath) : "";
      const payload = await request(endpoints.recoveryPoints + "/" + encodeURIComponent(pointId) + "/files" + query);
      if (state.recoveryFileBrowserRequests[pointId] !== requestNumber) return;
      const hasCurrent = payload && Object.prototype.hasOwnProperty.call(payload, "current_path");
      const currentPath = String(hasCurrent ? payload.current_path : pick(payload, "path", "relative_path") || requestedPath);
      const entries = payload && Array.isArray(payload.entries) ? payload.entries : payload && Array.isArray(payload.items) ? payload.items : [];
      const priorCapabilities = state.recoveryFileBrowserCapabilities[pointId] || {};
      state.recoveryFileBrowserCapabilities[pointId] = {
        path_selective_restore_supported: Object.prototype.hasOwnProperty.call(payload || {}, "path_selective_restore_supported") ? payload.path_selective_restore_supported === true : priorCapabilities.path_selective_restore_supported === true,
        selection_capabilities: payload && payload.selection_capabilities && typeof payload.selection_capabilities === "object" ? payload.selection_capabilities : priorCapabilities.selection_capabilities || {}
      };
      state.recoveryFileBrowsers[pointId] = { payload: payload || {}, currentPath, entries };
      delete state.recoveryFileBrowserErrors[pointId];
    } catch (error) {
      if (state.recoveryFileBrowserRequests[pointId] !== requestNumber) return;
      error.failedPath = requestedPath;
      state.recoveryFileBrowserErrors[pointId] = error;
    } finally {
      if (state.recoveryFileBrowserRequests[pointId] === requestNumber) state.recoveryFileBrowserLoading.delete(pointId);
    }
    render();
    if (focusEntries && recordId(selectedRecoveryPoint()) === pointId) {
      window.requestAnimationFrame(() => {
        const first = document.querySelector('[data-recovery-files="' + CSS.escape(pointId) + '"] button.source-browser-name, [data-recovery-files="' + CSS.escape(pointId) + '"] .source-browser-entry button, [data-recovery-files="' + CSS.escape(pointId) + '"] .source-browser-up:not([disabled]), [data-recovery-files="' + CSS.escape(pointId) + '"] .source-browser-crumb');
        if (first) first.focus();
      });
    }
  }

  function openRecoveryPointFiles(pointId) {
    if (!pointId) return;
    if (state.recoveryFileBrowsers[pointId]) {
      state.recoveryFileBrowserOpen.add(pointId);
      render();
      return;
    }
    loadRecoveryPointFiles(pointId, "", true);
  }

  function closeRecoveryPointFiles(pointId) {
    if (!pointId) return;
    state.recoveryFileBrowserOpen.delete(pointId);
    render();
    window.requestAnimationFrame(() => {
      const trigger = document.querySelector('[data-action="open-recovery-files"][data-id="' + CSS.escape(pointId) + '"]');
      if (trigger) trigger.focus();
    });
  }

  function renderRecoveryPointFiles(pointId) {
    const open = state.recoveryFileBrowserOpen.has(pointId);
    if (!open) {
      return '<section class="vault-dossier-section recovery-file-browser-shell"><div class="vault-section-head"><div><h3>Files & directories</h3><p>Explore the retained backup manifest without loading or reading the physical tape.</p></div><button class="button button-quiet button-small" type="button" data-action="open-recovery-files" data-id="' + esc(pointId) + '"><span aria-hidden="true">▰</span> Browse contents</button></div></section>';
    }
    const browser = state.recoveryFileBrowsers[pointId];
    const loading = state.recoveryFileBrowserLoading.has(pointId);
    const error = state.recoveryFileBrowserErrors[pointId];
    if (loading) {
      const loadingPath = browser ? browser.currentPath : "";
      return '<section class="vault-dossier-section recovery-file-browser-shell" data-recovery-files="' + esc(pointId) + '"><div class="source-browser-loading" role="status"><span class="spinner" aria-hidden="true"></span><strong>Opening retained folder…</strong><small>/' + esc(loadingPath) + "</small></div></section>";
    }
    if (error) {
      const retryPath = error.failedPath !== undefined ? error.failedPath : browser ? browser.currentPath : "";
      return '<section class="vault-dossier-section recovery-file-browser-shell" data-recovery-files="' + esc(pointId) + '"><div class="vault-section-head"><div><h3>Files & directories</h3><p>Retained manifest browser</p></div><button class="icon-button" type="button" data-action="close-recovery-files" data-id="' + esc(pointId) + '" aria-label="Close retained contents browser">&times;</button></div><div class="source-browser-error" role="alert"><span aria-hidden="true">!</span><div><strong>Could not load retained contents</strong><p>' + esc(errorMessage(error)) + '</p><button class="button button-quiet button-small" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path="' + esc(retryPath) + '">Try again</button></div></div></section>';
    }
    if (!browser) return "";
    const currentPath = browser.currentPath;
    const payload = browser.payload;
    const capabilities = recoveryFileSelectionCapabilities(pointId, payload);
    const parentPath = payload && Object.prototype.hasOwnProperty.call(payload, "parent_path") ? payload.parent_path : (currentPath ? sourceBrowserParent(currentPath) : null);
    const entries = browser.entries.slice().sort((left, right) => {
      const order = { directory: 0, file: 1, symlink: 2, other: 3 };
      const kindDifference = order[sourceBrowserEntryKind(left)] - order[sourceBrowserEntryKind(right)];
      if (kindDifference) return kindDifference;
      return String(pick(left, "name", "display_name") || "").localeCompare(String(pick(right, "name", "display_name") || ""), undefined, { numeric: true, sensitivity: "base" });
    });
    const truncated = payload && payload.truncated === true;
    const entryLimit = Number(pick(payload, "entry_limit")) || entries.length;
    const empty = '<div class="source-browser-empty"><span aria-hidden="true">□</span><strong>No retained entries in this directory</strong><small>The manifest reports an empty folder.</small></div>';
    const partialWarning = truncated
      ? '<div class="notice warning source-browser-partial"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Showing the first ' + esc(entryLimit) + ' retained entries in this folder</strong><span>Only this directory view is bounded. The retained manifest and tape archive are complete, and the backup itself was not limited to these rows. A selected folder still includes descendants that are not displayed here.</span></div></div>'
      : "";
    const boundary = capabilities.supported
      ? '<div class="notice info recovery-files-boundary"><span class="notice-icon" aria-hidden="true">✓</span><div class="notice-copy"><strong>Choose files and folders to restore</strong><span>Selections use exact retained manifest paths. Folders include every descendant, and selecting a parent replaces any separately selected children. Review the selection before starting a restore.</span></div></div>'
      : '<div class="notice info recovery-files-boundary"><span class="notice-icon" aria-hidden="true">i</span><div class="notice-copy"><strong>Browse retained recovery inventory</strong><span>This recovery point does not advertise path-selective restore. You can still inspect its manifest here and plan a complete-point restore from the dossier header.</span></div></div>';
    return '<section class="vault-dossier-section recovery-file-browser-shell" data-recovery-files="' + esc(pointId) + '"><div class="vault-section-head"><div><h3>Files & directories</h3><p>Catalog view from the content-addressed manifest.</p></div><button class="icon-button" type="button" data-action="close-recovery-files" data-id="' + esc(pointId) + '" aria-label="Close retained contents browser">&times;</button></div>' + boundary + partialWarning + '<div class="backup-source-browser retained-browser"><div class="source-browser-toolbar"><button class="icon-button source-browser-up" type="button" data-action="recovery-files-navigate" data-id="' + esc(pointId) + '" data-path="' + esc(parentPath || "") + '" aria-label="Open parent retained directory"' + (currentPath ? "" : " disabled") + '>↑</button><nav class="source-browser-breadcrumbs" aria-label="Retained backup path">' + recoveryFileBreadcrumbs(pointId, currentPath) + '</nav></div><div class="source-browser-context"><div><span>Retained path</span><code>/' + esc(currentPath) + '</code></div><span class="source-browser-scope ' + (capabilities.supported ? "snapshot" : "readonly") + '"><span aria-hidden="true">◇</span> ' + (capabilities.supported ? "Selectable manifest" : "Manifest evidence") + '</span></div><div class="source-browser-column-head" aria-hidden="true"><span>Name</span><span>' + (capabilities.supported ? "Restore scope" : "Action") + '</span></div><div class="source-browser-entries" role="list" aria-label="Retained files and directories in ' + esc(currentPath || "backup root") + '">' + (entries.length ? entries.map((entry) => recoveryFileEntry(entry, currentPath, pointId, capabilities)).join("") : empty) + '</div><p class="source-browser-live" role="status" aria-live="polite">' + esc(entries.length + (truncated ? "+ retained entries available; partial view loaded" : " retained entries loaded")) + "</p>" + renderRecoveryRestoreSelectionTray(pointId, capabilities, truncated) + "</div></section>";
  }

  const RESTORE_REHEARSAL_PHASES = [
    { name: "Preflight", detail: "Revalidate plan, drive, and tape", aliases: ["queued", "started", "preparing", "preflight"] },
    { name: "Restore files", detail: "Read the planned scope across its ordered tapes", aliases: ["reading", "restoring", "engine_dispatched", "engine_restore", "waiting_for_media", "media_required"] },
    { name: "Verify files", detail: "Hash and compare restored content", aliases: ["comparing", "restored_manifest", "comparison"] },
    { name: "Complete", detail: "Retain restore evidence", aliases: ["passed", "verified", "completed", "complete"] }
  ];

  function restoreRehearsalDetailPayload(rehearsal) {
    const detail = rehearsal && state.data.restoreRehearsalDetails[recordId(rehearsal)];
    return detail && typeof detail === "object" ? detail : {};
  }

  function restoreRehearsalDetailRecord(rehearsal) {
    const detail = restoreRehearsalDetailPayload(rehearsal);
    return detail && (detail.rehearsal || detail.run) || rehearsal;
  }

  function restoreRehearsalSelection(rehearsal) {
    const detail = restoreRehearsalDetailPayload(rehearsal);
    const record = restoreRehearsalDetailRecord(rehearsal) || {};
    const result = record.result && typeof record.result === "object" ? record.result : {};
    const selection = [pick(detail, "restore_scope", "selection", "restore_selection"), pick(record, "restore_scope", "selection", "restore_selection"), pick(result, "restore_scope", "selection", "restore_selection")]
      .find((value) => value && typeof value === "object" && !Array.isArray(value)) || {};
    const kind = String(pick(selection, "kind") || "complete_point");
    return {
      kind,
      paths: kind === "selected_paths" ? arrayValue(selection, "normalized_paths", "paths", "requested_paths").map(String) : [],
      selectionHash: pick(selection, "selection_hash", "sha256", "digest")
    };
  }

  function restoreRehearsalEvents(rehearsal) {
    return list(restoreRehearsalDetailPayload(rehearsal), "events");
  }

  function restoreRehearsalArtifacts(rehearsal) {
    return list(restoreRehearsalDetailPayload(rehearsal), "artifacts");
  }

  function restoreRehearsalVolumes(rehearsal) {
    const detail = restoreRehearsalDetailPayload(rehearsal);
    const record = restoreRehearsalDetailRecord(rehearsal) || {};
    const result = record.result && typeof record.result === "object" ? record.result : {};
    let volumes = arrayValue(detail, "volumes", "required_volumes");
    if (!volumes.length) volumes = arrayValue(record, "volumes", "required_volumes");
    if (!volumes.length) volumes = arrayValue(result, "volumes", "required_volumes");
    if (!volumes.length && pick(record, "expected_volume_label", "cartridge_label")) {
      volumes = [{
        volume_order: 1,
        cartridge_id: pick(record, "cartridge_id"),
        cartridge_label: pick(record, "expected_volume_label", "cartridge_label"),
        state: restoreRehearsalState(record)
      }];
    }
    return volumes.map((volume, index) => ({
      raw: volume,
      sequence: Number(pick(volume, "volume_order", "volume_sequence", "sequence", "order") || index + 1),
      cartridgeId: String(pick(volume, "cartridge_id", "media_id") || ""),
      label: String(volumeLabel(volume)),
      state: String(pick(volume, "state", "status", "restore_state") || "pending").toLowerCase()
    })).sort((left, right) => left.sequence - right.sequence);
  }

  function restoreRehearsalMediaRequest(rehearsal) {
    const detail = restoreRehearsalDetailPayload(rehearsal);
    const record = restoreRehearsalDetailRecord(rehearsal) || {};
    const result = record.result && typeof record.result === "object" ? record.result : {};
    const sources = [pick(detail, "media_request", "current_media_request"), pick(record, "media_request", "current_media_request"), pick(result, "media_request", "current_media_request")];
    return sources.find((value) => value && typeof value === "object" && !Array.isArray(value)) || {};
  }

  function restoreRehearsalMediaHandoff(rehearsal) {
    const detail = restoreRehearsalDetailPayload(rehearsal);
    const record = restoreRehearsalDetailRecord(rehearsal) || {};
    const result = record.result && typeof record.result === "object" ? record.result : {};
    const sources = [pick(detail, "media_handoff"), pick(record, "media_handoff"), pick(result, "media_handoff")];
    return sources.find((value) => value && typeof value === "object" && !Array.isArray(value)) || {};
  }

  function restoreHandoffOrder(rehearsal, key) {
    const handoff = restoreRehearsalMediaHandoff(rehearsal);
    const request = restoreRehearsalMediaRequest(rehearsal);
    const value = key === "next"
      ? pick(handoff, "next_volume_order", "volume_order", "volume_sequence") ?? pick(request, "volume_order", "volume_sequence")
      : pick(handoff, "current_volume_order", "loaded_volume_order") ?? pick(request, "current_volume_order");
    const order = Number(value);
    return Number.isInteger(order) && order > 0 ? order : null;
  }

  function restoreHandoffWaiting(rehearsal) {
    const record = restoreRehearsalDetailRecord(rehearsal) || {};
    const handoff = restoreRehearsalMediaHandoff(rehearsal);
    const stateValue = String(pick(handoff, "state") || "").toLowerCase();
    return pick(handoff, "required") === true && (pick(handoff, "waiting") === true || stateValue === "waiting_for_media" || restoreRehearsalPhase(record) === "waiting_for_media");
  }

  function restoreHandoffAccepted(rehearsal) {
    const handoff = restoreRehearsalMediaHandoff(rehearsal);
    const request = restoreRehearsalMediaRequest(rehearsal);
    return [pick(handoff, "state"), pick(request, "state")].some((value) => ["authorized", "loaded", "accepted", "resuming"].includes(String(value || "").toLowerCase()));
  }

  function restoreHandoffLabel(rehearsal) {
    const handoff = restoreRehearsalMediaHandoff(rehearsal);
    const request = restoreRehearsalMediaRequest(rehearsal);
    return String(pick(handoff, "next_cartridge_label", "next_volume_label", "expected_cartridge_label", "cartridge_label") || pick(request, "expected_cartridge_label", "cartridge_label", "expected_volume_label") || "");
  }

  function restoreHandoffTotal(rehearsal) {
    const total = Number(pick(restoreRehearsalMediaHandoff(rehearsal), "total_volumes", "volume_count") || restoreRehearsalVolumes(rehearsal).length);
    return Number.isInteger(total) && total > 0 ? total : restoreRehearsalVolumes(rehearsal).length;
  }

  function renderRestoreVolumeSequence(rehearsal) {
    const volumes = restoreRehearsalVolumes(rehearsal);
    if (!volumes.length) return "";
    const record = restoreRehearsalDetailRecord(rehearsal);
    const runState = restoreRehearsalState(record);
    const passed = ["passed", "verified", "completed", "complete"].includes(runState);
    const waiting = restoreHandoffWaiting(rehearsal);
    const accepted = restoreHandoffAccepted(rehearsal);
    const nextOrder = restoreHandoffOrder(rehearsal, "next");
    const loadedVolume = volumes.find((volume) => volume.state === "loaded");
    const currentOrder = restoreHandoffOrder(rehearsal, "current") || (loadedVolume && loadedVolume.sequence) || (accepted && nextOrder) || (!waiting && restoreRehearsalActive(record) ? 1 : null);
    const rows = volumes.map((volume) => {
      const explicitDone = ["read", "restored", "completed", "complete", "verified"].includes(volume.state);
      const done = passed || explicitDone || Boolean(nextOrder && volume.sequence < nextOrder);
      const next = waiting && volume.sequence === nextOrder;
      const current = !next && !done && volume.sequence === currentOrder;
      const stateText = done ? "Read" : next ? "Required next" : current ? accepted ? "Accepted; rechecking" : "Loaded now" : "Pending";
      return '<li class="' + (done ? "done" : next ? "next" : current ? "current" : "pending") + '"' + (next || current ? ' aria-current="step"' : "") + '><span class="restore-volume-marker">' + esc(done ? "✓" : volume.sequence) + '</span><span><strong>Tape ' + esc(volume.sequence) + '</strong><code>' + esc(volume.label) + '</code><small>' + esc(stateText) + "</small></span></li>";
    }).join("");
    return '<div class="backup-volume-plan restore-volume-plan"><span>Exact ordered restore media</span><ol>' + rows + "</ol></div>";
  }

  function restoreRehearsalPhase(rehearsal) {
    const record = restoreRehearsalDetailRecord(rehearsal);
    const events = restoreRehearsalEvents(rehearsal).slice().sort((left, right) => new Date(pick(right, "occurred_at", "created_at") || 0) - new Date(pick(left, "occurred_at", "created_at") || 0));
    const latest = events[0];
    const evidence = latest && latest.evidence && typeof latest.evidence === "object" ? latest.evidence : {};
    const result = record && record.result && typeof record.result === "object" ? record.result : {};
    return String(pick(record, "phase", "current_phase") || pick(result, "phase", "current_phase") || pick(evidence, "phase", "current_phase") || pick(latest, "event_type", "to_state", "phase") || restoreRehearsalState(record)).toLowerCase();
  }

  function restoreRehearsalPhaseIndex(rehearsal) {
    const record = restoreRehearsalDetailRecord(rehearsal);
    if (["passed", "verified", "completed", "complete"].includes(restoreRehearsalState(record))) return RESTORE_REHEARSAL_PHASES.length - 1;
    const phase = restoreRehearsalPhase(rehearsal);
    const index = RESTORE_REHEARSAL_PHASES.findIndex((item) => item.aliases.includes(phase));
    return index >= 0 ? index : 0;
  }

  function renderRestoreRehearsalTrack(rehearsal) {
    const current = restoreRehearsalPhaseIndex(rehearsal);
    const currentState = restoreRehearsalState(restoreRehearsalDetailRecord(rehearsal));
    const passed = ["passed", "verified", "completed", "complete"].includes(currentState);
    const failed = ["failed", "blocked", "interrupted", "cancelled", "canceled"].includes(currentState);
    const selectedScope = restoreRehearsalSelection(rehearsal).kind === "selected_paths";
    return '<div class="phase-track restore-rehearsal-track" aria-label="Restore run phases">' + RESTORE_REHEARSAL_PHASES.map((phase, index) => {
      const phaseClass = passed || index < current ? " done" : index === current ? failed ? " failed" : " current" : "";
      const detail = phase.name === "Restore files" && selectedScope ? "Read only the server-planned selected scope" : phase.detail;
      return '<div class="phase' + phaseClass + '"' + (index === current && !passed ? ' aria-current="step"' : "") + '><span class="phase-marker">' + esc(passed || index < current ? "✓" : index + 1) + '</span><strong>' + esc(phase.name) + '</strong><small>' + esc(detail) + "</small></div>";
    }).join("") + "</div>";
  }

  function renderRestoreRehearsalTimeline(rehearsal) {
    const events = restoreRehearsalEvents(rehearsal);
    if (!events.length) return '<div class="vault-section-empty compact">The first durable worker event has not arrived yet.</div>';
    return '<ol class="timeline restore-rehearsal-timeline">' + events.map((event) => {
      const evidence = event && event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      const detail = pick(evidence, "detail", "message", "path", "reason") || pick(event, "detail", "reason") || "Evidence recorded";
      return '<li class="timeline-item"><time class="timeline-time">' + esc(date(pick(event, "occurred_at", "created_at"))) + '</time><span class="timeline-marker" aria-hidden="true"></span><div class="timeline-copy"><strong>' + esc(human(pick(event, "event_type", "to_state", "phase") || "event")) + '</strong><span>' + esc(detail) + "</span></div></li>";
    }).join("") + "</ol>";
  }

  function renderRestoreRehearsalArtifacts(rehearsal) {
    const artifacts = restoreRehearsalArtifacts(rehearsal);
    if (!artifacts.length) return '<div class="vault-section-empty compact">Evidence artifacts will appear as physical phases finish.</div>';
    return '<ul class="vault-artifact-list restore-rehearsal-artifacts">' + artifacts.map((artifact) => '<li><div><strong>' + esc(human(pick(artifact, "artifact_kind", "kind") || "artifact")) + '</strong><span>' + esc(pick(artifact, "size_bytes") == null ? "Retained evidence" : bytes(pick(artifact, "size_bytes"))) + '</span></div><code>' + esc(label(pick(artifact, "sha256", "digest"))) + "</code></li>").join("") + "</ul>";
  }

  function renderRestoreRehearsal(rehearsal) {
    if (!rehearsal) return "";
    const id = recordId(rehearsal);
    const record = restoreRehearsalDetailRecord(rehearsal);
    const runState = restoreRehearsalState(record);
    const active = restoreRehearsalActive(record);
    const error = state.errors["restoreRehearsal:" + id];
    const result = record && record.result && typeof record.result === "object" ? record.result : {};
    const resultDetail = pick(record, "failure_detail", "detail") || pick(result, "failure_detail", "detail", "message");
    const volumes = restoreRehearsalVolumes(rehearsal);
    const multiVolume = volumes.length > 1;
    const selection = restoreRehearsalSelection(rehearsal);
    const selectedScope = selection.kind === "selected_paths";
    const waiting = restoreHandoffWaiting(rehearsal);
    const mediaAccepted = restoreHandoffAccepted(rehearsal);
    const nextOrder = restoreHandoffOrder(rehearsal, "next");
    const loadedVolume = volumes.find((volume) => volume.state === "loaded");
    const currentOrder = restoreHandoffOrder(rehearsal, "current") || (loadedVolume && loadedVolume.sequence) || (mediaAccepted && nextOrder) || (!waiting && active ? 1 : null);
    const currentVolume = volumes.find((volume) => volume.sequence === currentOrder);
    const nextLabel = restoreHandoffLabel(rehearsal) || (volumes.find((volume) => volume.sequence === nextOrder) || {}).label || "";
    const totalVolumes = restoreHandoffTotal(rehearsal) || volumes.length;
    const facts = [
      ["Run", id],
      ["Plan", pick(record, "plan_id", "restore_plan_id")],
      ["Drive", pick(record, "expected_stable_id", "drive_stable_id", "drive_id")],
      [volumes.length === 1 ? "Cartridge" : "Archive tapes", volumes.length ? volumes.map((volume) => volume.sequence + ". " + volume.label).join(" → ") : pick(record, "expected_volume_label", "cartridge_label", "expected_cartridge_label")],
      ["Current tape", currentVolume ? currentVolume.sequence + ". " + currentVolume.label : null],
      ["Next tape", waiting ? (nextOrder ? nextOrder + ". " : "") + (nextLabel || "Exact recorded tape") : null],
      ["Restore scope", selectedScope ? selection.paths.length + " selected path" + (selection.paths.length === 1 ? "" : "s") : "Complete recovery point"],
      ["Selected paths", selectedScope ? selection.paths.join(" · ") : null],
      ["Selection SHA-256", selectedScope ? selection.selectionHash : null],
      ["Destination", pick(record, "destination_subpath", "destination", "restore_destination")],
      ["Started", date(pick(record, "started_at", "created_at"))],
      ["Finished", pick(record, "finished_at") ? date(pick(record, "finished_at")) : null]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "");
    let outcome = '<div class="notice info"><span class="notice-icon" aria-hidden="true">▶</span><div class="notice-copy"><strong>' + esc(human(restoreRehearsalPhase(rehearsal))) + '</strong><span>Keep ' + esc(currentVolume ? currentVolume.label : "the requested tape") + ' loaded and the isolated destination online. Cancellation is honored only at a safe boundary.</span></div></div>';
    if (mediaAccepted) outcome = '<div class="notice info restore-media-handoff"><span class="notice-icon" aria-hidden="true">✓</span><div class="notice-copy"><strong>Tape accepted; legacy Restore run is resuming</strong><span>Keep the selected drive and exact loaded tape available while the compatible legacy reader validates its on-tape label and continues the same restore job.</span></div></div>';
    if (waiting) outcome = '<div class="notice warning restore-media-handoff"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Load tape ' + esc(nextOrder || "?") + ' of ' + esc(totalVolumes || "?") + ': ' + esc(nextLabel || "exact recorded cartridge") + '</strong><span>The Restore run is durably paused at a read-only media boundary. Unload the previous tape, insert this exact next cartridge, and confirm it below. TapeScale will not erase, relabel, or append to it.</span></div><button class="button button-primary" type="button" data-action="open-restore-media-handoff" data-id="' + esc(id) + '">Load exact next tape</button></div>';
    if (["passed", "verified", "completed", "complete"].includes(runState)) outcome = '<div class="notice success"><span class="notice-icon" aria-hidden="true">✓</span><div class="notice-copy"><strong>Legacy Restore run passed</strong><span>The compatible legacy reader restored ' + (selectedScope ? "the planned selected content" : "the complete retained recovery point") + ' from physical tape and TapeScale independently matched the restored manifest evidence.</span></div></div>';
    if (["failed", "blocked", "interrupted", "cancelled", "canceled"].includes(runState)) outcome = '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Restore run ' + esc(runState) + '</strong><span>' + esc(resultDetail || "Inspect the durable activity below for the terminal evidence.") + "</span></div></div>";
    const cancel = active ? '<button class="button button-danger button-small" type="button" data-action="open-cancel-restore-rehearsal" data-id="' + esc(id) + '">Request safe cancel</button>' : "";
    const liveTransfer = renderBackupLiveThroughput({ state: waiting ? "waiting_for_media" : runState, result });
    return '<article class="restore-rehearsal-run"><header><div><span class="vault-kicker">Attended ' + (multiVolume ? "multi-tape" : "single-tape") + " · " + (selectedScope ? "selected-path" : "complete-point") + ' restore</span><h4>Restore run</h4><code>' + esc(id) + '</code></div><div class="restore-rehearsal-actions">' + status(runState) + '<button class="button button-quiet button-small" type="button" data-action="download-restore-rehearsal-evidence" data-id="' + esc(id) + '">Download restore evidence</button>' + cancel + '</div></header>' + renderRestoreRehearsalTrack(rehearsal) + '<div class="restore-rehearsal-body">' + (error ? '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not refresh run evidence</strong><span>' + esc(errorMessage(error)) + '</span></div></div>' : "") + outcome + liveTransfer + renderRestoreVolumeSequence(rehearsal) + '<dl class="restore-result-facts">' + facts.map(([name, value]) => '<dt>' + esc(name) + '</dt><dd class="mono">' + esc(value) + "</dd>").join("") + '</dl><div class="restore-rehearsal-evidence-grid"><section><h5>Restore activity</h5>' + renderRestoreRehearsalTimeline(rehearsal) + '</section><section><h5>Restore evidence</h5>' + renderRestoreRehearsalArtifacts(rehearsal) + "</section></div></div></article>";
  }

  function renderRestoreRehearsals(pointId) {
    const pointSummary = state.data.recoveryPoints.find((point) => recordId(point) === String(pointId));
    const pointDetail = recoveryPointDetail(pointId);
    const pointRecord = pointDetail && pointDetail.recovery_point && typeof pointDetail.recovery_point === "object" ? pointDetail.recovery_point : pointSummary;
    const pointOrigin = pointDetail && pointDetail.origin && typeof pointDetail.origin === "object" ? pointDetail.origin : {};
    const nativeRestorePending = String(pick(pointRecord, "format_version") || "").startsWith("tapescale-native-v") || String(pick(pointOrigin, "engine_name") || "") === "TapeScale Native";
    const pointVerified = recoveryPointState(pointRecord) === "verified";
    const runs = restoreRehearsalsForPoint(pointId);
    if (!runs.length) return '<section class="vault-dossier-section restore-rehearsals"><div class="vault-section-head"><div><h3>Restore runs</h3><p>' + (!pointVerified ? "This unsuccessful or retired outcome is audit history, not a recovery source." : nativeRestorePending ? "Offline recovery is available with the independent tapescale-recovery utility. In-console native restore execution is still pending." : "A compatible legacy recovery point can run an attended restore only when the server offers that exact execution contract.") + '</p></div><span>0 runs</span></div><div class="vault-section-empty">' + (!pointVerified ? "Recovery planning is unavailable because this point is not verified." : nativeRestorePending ? "Use tapescale-recovery offline; console restore pending." : "No Restore run has been started for this recovery point.") + '</div></section>';
    const selected = selectedRestoreRehearsal();
    const choices = runs.length > 1 ? '<div class="restore-rehearsal-picker" role="list" aria-label="Restore run history">' + runs.map((run) => {
      const volumes = restoreRehearsalVolumes(run);
      const nextOrder = restoreHandoffOrder(run, "next");
      const nextLabel = restoreHandoffLabel(run);
      const mediaSummary = restoreHandoffWaiting(run)
        ? "Needs tape " + (nextOrder || "?") + (nextLabel ? " · " + nextLabel : "")
        : volumes.length ? volumes.length + " tape" + (volumes.length === 1 ? "" : "s") + " · " + volumes.map((volume) => volume.label).join(" → ") : recordId(run);
      return '<button class="' + (recordId(run) === recordId(selected) ? "active" : "") + '" type="button" data-action="select-restore-rehearsal" data-id="' + esc(recordId(run)) + '"><span>' + status(restoreRehearsalState(run)) + '</span><strong>' + esc(date(pick(run, "created_at", "started_at"))) + '</strong><small>' + esc(mediaSummary) + "</small></button>";
    }).join("") + "</div>" : "";
    if (selected && !state.data.restoreRehearsalDetails[recordId(selected)] && !state.restoreRehearsalDetailLoading.has(recordId(selected)) && !state.errors["restoreRehearsal:" + recordId(selected)]) window.setTimeout(() => loadRestoreRehearsalDetail(recordId(selected)), 0);
    return '<section class="vault-dossier-section restore-rehearsals"><div class="vault-section-head"><div><h3>Restore runs</h3><p>Every attempt retains its ordered media, current handoff, physical read, file verification, and cancellation evidence.</p></div><span>' + runs.length + " run" + (runs.length === 1 ? "" : "s") + "</span></div>" + choices + renderRestoreRehearsal(selected) + "</section>";
  }

  function nativeRestoreSupported(point) {
    return point?.format_version === "tapescale-native-v2" && recoveryPointState(point) === "verified"
      && recoveryPointRepresentation(point) === "file" && point.level === "full";
  }

  function nativeRestoreActive(run) {
    return !RECOVERY_TERMINAL_STATES.has(run.state);
  }

  function nativeRestoreHistory(pointId) {
    return state.data.nativeRestores.filter((run) => run.recovery_point_id === pointId)
      .sort((a, b) => Number(nativeRestoreActive(b)) - Number(nativeRestoreActive(a)) || Date.parse(b.created_at) - Date.parse(a.created_at));
  }

  function nativeRestoreScope(paths) {
    if (!paths.length) return '<strong>Entire backup</strong>';
    return '<strong>' + paths.length + ' selected path' + (paths.length === 1 ? "" : "s") + '</strong><ul class="native-restore-paths">' +
      paths.map((path) => '<li><code>' + esc(path) + '</code></li>').join("") + '</ul>';
  }

  function renderNativeRestoreRun(run) {
    const tapes = list(run, "media_labels");
    const captured = count(run.captured_volumes);
    const nextTape = tapes[captured];
    const active = nativeRestoreActive(run);
    const cancelling = active && run.cancel_requested;
    const title = cancelling ? "Stopping at a safe boundary" :
      run.state === "waiting_for_media" && nextTape ? "Load tape " + (captured + 1) + " of " + tapes.length + " · " + nextTape :
      run.state === "capturing" && nextTape ? "Reading " + nextTape :
      run.state === "completed" ? "Files restored and verified" :
      run.state === "restoring" ? "Extracting files" :
      run.state === "verifying" ? "Comparing restored files" : human(run.state);
    const tapeList = tapes.map((tape, index) =>
      '<li class="' + (index < captured ? "done" : active && index === captured ? "current" : "") + '">' +
      '<span>' + (index < captured ? "✓" : index + 1) + '</span><code>' + esc(tape) + '</code></li>').join("");
    const cancel = active && !cancelling
      ? '<button class="button button-small" type="button" data-action="cancel-native-restore" data-id="' + esc(run.id) + '">Cancel restore</button>' : "";
    const destination = run.destination_subpath
      ? '<div class="native-restore-destination"><small>' + (run.state === "completed" ? "Verified files" : "Destination") + '</small><code>/restore/' + esc(run.destination_subpath) + '</code></div>' : "";
    return '<article class="native-restore"><header><strong>' + esc(title) + '</strong>' + status(human(run.state)) + '</header>' +
      '<p>' + esc(run.detail) + '</p>' +
      (run.state === "capturing" && run.current_volume_bytes != null ? '<strong>' + esc(bytes(run.current_volume_bytes)) + ' read from this tape</strong>' : "") +
      (tapes.length ? '<small>' + captured + " of " + tapes.length + ' tapes captured</small><ol class="native-restore-tapes">' + tapeList + '</ol>' : "") +
      (run.logical_bytes != null ? '<small>Restore size · ' + esc(bytes(run.logical_bytes)) + '</small>' : "") +
      destination + '<details><summary>Restore details</summary>' + nativeRestoreScope(list(run, "requested_paths")) +
      '<code>' + esc(run.id) + '</code></details><footer><small>Updated ' + esc(date(run.updated_at || run.created_at)) + '</small>' + cancel + '</footer></article>';
  }

  function renderNativeRestoreHistory(pointId) {
    const runs = nativeRestoreHistory(pointId);
    const latest = runs[0];
    const older = runs.length > 1 ? '<details class="native-restore-older"><summary>Previous restores (' + (runs.length - 1) + ')</summary>' +
      runs.slice(1).map(renderNativeRestoreRun).join("") + '</details>' : "";
    return '<section class="vault-dossier-section native-restore-history" data-native-history="' + esc(pointId) + '">' +
      (state.errors.nativeRestores ? noticeFor("nativeRestores") : "") +
      (latest ? '<h3>Restore activity</h3>' + renderNativeRestoreRun(latest) + older : "") + '</section>';
  }

  function renderOtherNativeRestores(pointId) {
    return '<div data-native-other>' + state.data.nativeRestores
      .filter((run) => nativeRestoreActive(run) && run.recovery_point_id !== pointId)
      .map((run) => '<a class="section-link" href="#restore/' + esc(encodeURIComponent(run.recovery_point_id)) + '">Restore · ' +
        esc(human(run.state)) + ' · ' + esc(list(run, "media_labels").join(" → ")) + ' →</a>').join("") + '</div>';
  }

  function rememberNativeRestore(run) {
    if (!run?.id || !run.recovery_point_id || !run.state) throw new Error("Refresh the Recovery vault to check whether the restore was accepted.");
    state.data.nativeRestores = [run, ...state.data.nativeRestores.filter((item) => item.id !== run.id)];
    render();
    scheduleNativeRestorePoll();
  }

  function openNativeRestore(point, paths) {
    const id = recordId(point);
    if (!nativeRestoreSupported(point) || !Array.isArray(paths) || paths.some((path) => !retainedRestorePath(path))) {
      toast("Cannot restore this selection", "Refresh the recovery point and review the selected paths.");
      return;
    }
    if (state.errors.nativeRestores || nativeRestoreHistory(id).some(nativeRestoreActive)) {
      toast("Check restore activity", "Refresh the Recovery vault or wait for the current restore to finish.");
      return;
    }
    const tapes = recoveryPointVolumes(recoveryPointDetail(id), point).map(volumeLabel);
    const scope = paths.slice();
    const body = [
      '<form id="native-restore-form">',
      '<div class="restore-plan-point"><div><small>Recovery point</small><strong>' + esc(point.dataset_name) + '</strong><code>' + esc(date(point.recovery_time)) + '</code></div></div>',
      '<section class="restore-plan-scope"><div><span>Restore scope</span>' + nativeRestoreScope(scope) + '</div></section>',
      '<div class="restore-plan-media"><span>Read tapes in order</span><strong>' + esc(tapes.join(" → ") || "The worker will check the recorded tape set") + '</strong></div>',
      '<p>Load the first tape in the original drive. The worker reads every required tape, including for selected files. Tape contents stay unchanged.</p>',
      '<p>TapeScale restores into a new folder under <code>/restore</code> and verifies the files. Keep enough space on the restore dataset for the complete encoded archive and the restored files.</p>',
      '<p class="notice danger" role="alert" hidden></p>',
      '<div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button>',
      '<button class="button button-primary" type="submit">' + (scope.length ? "Restore selected files" : "Restore entire backup") + '</button></div></form>'
    ].join("");
    openModal("Restore from tape", body);
    const form = modalLayer.querySelector("#native-restore-form");
    form.addEventListener("submit", (event) => {
      event.preventDefault();
      submitNativeRestore(form, id, scope);
    });
  }

  async function submitNativeRestore(form, pointId, paths) {
    const submit = form.querySelector('[type="submit"]');
    if (submit.disabled) return;
    submit.disabled = true;
    submit.textContent = "Queuing…";
    try {
      const response = await request(endpoints.nativeRestores, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ recovery_point_id: pointId, paths, actor: "Web operator" })
      });
      if (response?.restore?.recovery_point_id !== pointId) throw new Error("No matching restore was returned.");
      if (form.isConnected) closeModal();
      rememberNativeRestore(response.restore);
      toast("Restore queued", "See Restore activity for the required tape and destination.");
      if (state.route === "restore") main.querySelector("[data-native-history]")?.scrollIntoView({ block: "nearest" });
    } catch (error) {
      // A lost response can leave an accepted job. Never replay a restore on an ambiguous result.
      const message = errorMessage(error) + " Check Restore activity before trying again.";
      if (form.isConnected) {
        const warning = form.querySelector('[role="alert"]');
        warning.textContent = message;
        warning.hidden = false;
        submit.textContent = "Check restore activity";
      } else toast("Check restore activity", message);
      await loadOne("nativeRestores");
      render();
      scheduleNativeRestorePoll();
    }
  }

  async function cancelNativeRestore(button) {
    const id = button.dataset.id;
    const current = state.data.nativeRestores.find((run) => run.id === id);
    if (!current || !nativeRestoreActive(current) || current.cancel_requested || !window.confirm("Stop this restore at the next safe boundary?")) return;
    button.disabled = true;
    try {
      const result = await request(endpoints.nativeRestores + "/" + encodeURIComponent(id) + "/cancel", { method: "POST" });
      if (result?.restore?.id !== id) throw new Error("No matching restore was returned.");
      rememberNativeRestore(result.restore);
    } catch (error) {
      button.disabled = false;
      toast("Check restore activity", errorMessage(error));
    }
  }

  function scheduleNativeRestorePoll() {
    if (state.nativeRestorePollTimer) window.clearTimeout(state.nativeRestorePollTimer);
    const active = state.data.nativeRestores.filter(nativeRestoreActive);
    if (!active.length) return;
    state.nativeRestorePollTimer = window.setTimeout(async () => {
      await loadOne("nativeRestores");
      const finished = state.data.nativeRestores.find((run) => !nativeRestoreActive(run) && active.some((prior) => prior.id === run.id));
      if (finished) toast("Restore " + human(finished.state), finished.detail);
      // Preserve the current file selection, keyboard focus and scroll position while reading tapes.
      if (state.route === "restore") {
        const id = recordId(selectedRecoveryPoint());
        const history = main.querySelector("[data-native-history]");
        const others = main.querySelector("[data-native-other]");
        if (history && history.dataset.nativeHistory === id) {
          const oldRun = active.find((run) => run.recovery_point_id === id);
          const current = nativeRestoreHistory(id)[0];
          if (oldRun?.updated_at !== current?.updated_at || state.errors.nativeRestores || history.querySelector(".notice")) {
            history.outerHTML = renderNativeRestoreHistory(id);
          }
        }
        if (others) others.outerHTML = renderOtherNativeRestores(id);
      }
      scheduleNativeRestorePoll();
    }, 3500);
  }

  function renderRecoveryPointDossier(summary) {
    const id = recordId(summary);
    const detail = recoveryPointDetail(id);
    const point = detail && detail.recovery_point && typeof detail.recovery_point === "object" ? detail.recovery_point : summary;
    const volumes = recoveryPointVolumes(detail, point);
    const verifications = detail ? list(detail, "verifications") : [];
    const dependencies = detail ? list(detail, "dependencies") : [];
    const holds = detail ? list(detail, "holds") : [];
    const artifacts = detail ? list(detail, "artifacts") : [];
    const events = detail ? list(detail, "events") : [];
    const origin = detail && detail.origin && typeof detail.origin === "object" ? detail.origin : {};
    const native = nativeRestoreSupported(point);
    const nativeRestorePending = !native && (String(pick(point, "format_version") || "").startsWith("tapescale-native-v") || String(pick(origin, "engine_name") || "") === "TapeScale Native");
    const pointState = recoveryPointState(point);
    const pointVerified = pointState === "verified";
    const detailError = state.errors["recoveryPoint:" + id];
    const loadingDetail = state.recoveryPointDetailLoading.has(id) || (!detail && !detailError);
    const dataset = pick(point, "dataset_name", "source", "dataset", "logical_root");
    const representation = recoveryPointRepresentation(point);
    const fullReadback = evidenceOutcome(verifications, "full_readback");
    const restoreTest = evidenceOutcome(verifications, "restore_test");
    const coverage = point && point.coverage && typeof point.coverage === "object" ? point.coverage : {};
    const facts = [
      ["Recovery time", date(pick(point, "recovery_time", "created_at"))],
      ["Representation", human(representation)],
      ["Backup level", human(pick(point, "level") || "unknown")],
      ["Format version", pick(point, "format_version")],
      ["Source scope", pick(point, "source_scope_hash")],
      ["Manifest SHA-256", pick(point, "manifest_digest")],
      ["Logical size", (() => { const value = recoveryPointLogicalBytes(point); return value == null ? null : bytes(value); })()],
      ["Expires", pick(point, "indefinite") === true ? "Indefinite retention" : date(pick(point, "expires_at"))],
      ["Key lineage", pick(point, "key_lineage_id") || "No key lineage recorded"]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "");
    let feedback = "";
    if (loadingDetail) feedback = '<div class="notice info vault-detail-notice"><span class="notice-icon" aria-hidden="true">↻</span><div class="notice-copy"><strong>Loading durable recovery evidence</strong><span>The summary is visible while TapeScale assembles the ordered media and verification record.</span></div></div>';
    if (detailError) feedback = '<div class="notice danger vault-detail-notice"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load the recovery dossier</strong><span>' + esc(errorMessage(detailError)) + '</span></div><button class="button button-small" type="button" data-action="retry-recovery-point" data-id="' + esc(id) + '">Retry</button></div>';
    const retiredLegacy = pick(coverage, "legacy_format_retired") === true;
    const restoreBoundary = !pointVerified
      ? '<div class="vault-plan-boundary"><strong>Not a valid recovery point</strong><span>' + (retiredLegacy ? "This Bacula-era point was retired during the Native v1 migration because no valid legacy media remain. Its records are audit history only." : "This outcome is not verified. Recovery planning and execution are unavailable.") + '</span></div>'
      : !detail ? ""
      : native ? '<div class="vault-plan-boundary"><strong>Restore from tape</strong><span>Choose files and folders below or restore everything. Each restore goes into a separate folder on your restore dataset.</span></div>'
      : nativeRestorePending
        ? '<div class="vault-plan-boundary"><strong>Offline recovery available · in-console restore pending</strong><span>This DAR recovery point is cataloged, browseable, and physically read back. Use the independent tapescale-recovery utility on a recovery host; this console will not dispatch native restore yet.</span></div>'
        : '<div class="vault-plan-boundary"><strong>Legacy restore path</strong><span>Planning and execution are offered only when the server returns an exact compatible legacy restore contract.</span></div>';
    const planAction = pointVerified && detail ? '<button class="button button-primary" type="button" data-action="open-restore-plan" data-id="' + esc(id) + '">' + (native ? "Restore entire backup" : nativeRestorePending ? "Review plan · recover offline" : "Plan a legacy restore") + '</button>' : "";
    return '<article class="panel vault-dossier"><header class="vault-dossier-hero"><div><span class="vault-kicker">Recovery point · ' + esc(human(representation)) + '</span><div class="vault-dossier-title"><h2>' + esc(label(dataset)) + '</h2>' + status(pointState) + '</div><p class="mono">' + esc(id) + '</p><span>' + esc(date(pick(point, "recovery_time", "created_at"))) + " · " + esc(human(pick(point, "level") || "unknown")) + ' backup</span></div><div class="vault-dossier-actions"><button class="button button-quiet" type="button" data-action="download-recovery-evidence" data-id="' + esc(id) + '">Download evidence</button>' + planAction + '</div></header>' + restoreBoundary + feedback + (native ? renderNativeRestoreHistory(id) : "") + renderRecoveryPointFiles(id) + (native || !detail ? "" : renderRestoreRehearsals(id)) + '<section class="vault-proof-grid">' + renderVaultProof("Full media readback", fullReadback, verifications.length ? "Recorded independently of write completion" : "Loading verification evidence") + renderVaultProof("Isolated restore test", restoreTest, verifications.length ? "Application recovery evidence" : "Loading verification evidence") + renderVaultProof("Required media", volumes.length ? "recorded" : "missing", volumes.length + " cartridge" + (volumes.length === 1 ? "" : "s") + " in read order") + renderVaultProof("Dependencies", dependencies.length ? "required" : "ready", dependencies.length ? dependencies.length + " prerequisite recovery point(s)" : "No earlier recovery point required") + '</section><section class="vault-dossier-section"><div class="vault-section-head"><div><h3>Required media in read order</h3><p>Load cartridges in this exact volume sequence. Engine record boundaries are retained for reconstruction.</p></div><span>' + volumes.length + " volume" + (volumes.length === 1 ? "" : "s") + '</span></div>' + renderRecoveryVolumes(volumes) + '</section><section class="vault-dossier-section"><div class="vault-section-head"><div><h3>Verification evidence</h3><p>Write completion, full readback, and restore testing remain separate claims.</p></div><span>' + verifications.length + " record" + (verifications.length === 1 ? "" : "s") + '</span></div>' + renderRecoveryVerifications(verifications) + '</section><div class="vault-two-column"><section class="vault-dossier-section"><div class="vault-section-head"><div><h3>Recovery contract</h3><p>The durable identity and retention boundary.</p></div></div><dl class="vault-facts">' + facts.map(([name, value]) => "<dt>" + esc(name) + '</dt><dd class="' + (/hash|manifest|lineage|format/i.test(name) ? "mono" : "") + '">' + esc(value) + "</dd>").join("") + '</dl>' + (Object.keys(coverage).length ? '<details class="vault-json"><summary>Recorded coverage</summary><pre>' + esc(JSON.stringify(coverage, null, 2)) + "</pre></details>" : "") + '</section><section class="vault-dossier-section"><div class="vault-section-head"><div><h3>Dependencies & holds</h3><p>Every prerequisite remains visible before planning.</p></div></div><h4>Dependencies</h4>' + renderDependencyList(dependencies, "This is a self-contained full recovery point.") + '<h4>Active holds</h4>' + renderDependencyList(holds, "No active hold was returned.") + '</section></div><section class="vault-dossier-section"><div class="vault-section-head"><div><h3>Origin & retained evidence</h3><p>Correlation data for the job, physical exercise, catalog, and content-addressed artifacts.</p></div></div><div class="vault-origin-grid"><div><h4>Origin</h4>' + renderOrigin(origin, point) + '</div><div><h4>Artifacts</h4>' + renderRecoveryArtifacts(artifacts) + "</div></div>" + renderRecoveryEventsForVault(events) + "</section></article>";
  }

  function renderRestore() {
    const points = orderedRecoveryPoints();
    let html = pageHead("Recovery vault", "Browse files and restore verified Native v2 backups from tape.", refreshButton()) + noticeFor("recoveryPoints") + noticeFor("restoreRehearsals");
    if (!points.length) return html + empty("No recovery points", state.errors.recoveryPoints ? "Recovery points could not be loaded." : "A verified Full backup or physical recovery exercise will create the first durable recovery point.", '<a class="button button-primary" href="#jobs">Open Backup Center</a> <a class="button button-quiet" href="#recovery-lab">Open recovery exercise</a>');
    const selected = selectedRecoveryPoint();
    html += renderOtherNativeRestores(recordId(selected));
    const verifiedPoints = points.filter((point) => recoveryPointState(point) === "verified");
    const verified = verifiedPoints.length;
    const tapes = new Set(points.flatMap(recoveryPointMediaLabels));
    const logicalBytes = verifiedPoints.reduce((total, point) => {
      const value = Number(recoveryPointLogicalBytes(point));
      return total + (Number.isFinite(value) && value >= 0 ? value : 0);
    }, 0);
    const lastVerified = verifiedPoints[0];
    html += '<section class="panel metric-strip vault-metrics"><div class="metric"><span>Recovery points</span><strong>' + points.length + '</strong><small>All retained outcomes</small></div><div class="metric"><span>Verified</span><strong>' + verified + '</strong><small>Ready for prerequisite planning</small></div><div class="metric"><span>Cataloged media</span><strong>' + tapes.size + '</strong><small>Unique cartridge labels</small></div><div class="metric"><span>Protected data</span><strong>' + (logicalBytes ? esc(bytes(logicalBytes)) : "—") + '</strong><small>' + (lastVerified ? "Latest verified " + esc(date(pick(lastVerified, "recovery_time", "created_at"))) : "No verified point yet") + "</small></div></section>";
    const dossier = renderRecoveryPointDossier(selected);
    html += '<div class="vault-layout section">' + renderRecoveryPointCatalog(points, selected) + dossier + "</div>";
    const selectedId = recordId(selected);
    if (selectedId && !recoveryPointDetail(selectedId) && !state.recoveryPointDetailLoading.has(selectedId) && !state.errors["recoveryPoint:" + selectedId]) {
      window.setTimeout(() => loadRecoveryPointDetail(selectedId), 0);
    }
    return html;
  }

  function orderedRecoveryExercises() {
    return state.data.recoveryExercises.slice().sort((left, right) => new Date(pick(right, "created_at", "started_at") || 0) - new Date(pick(left, "created_at", "started_at") || 0));
  }

  function recoveryExerciseState(exercise) {
    return String(pick(exercise, "state", "status") || "queued").toLowerCase();
  }

  function recoveryExercisePhase(exercise) {
    const result = exercise && exercise.result && typeof exercise.result === "object" ? exercise.result : {};
    const evidence = result.evidence && typeof result.evidence === "object" ? result.evidence : {};
    const detail = exercise && state.data.recoveryExerciseDetails[recordId(exercise)];
    const events = detail ? list(detail, "events") : [];
    const orderedEvents = events.slice().sort((left, right) => {
      const timeDifference = new Date(pick(right, "occurred_at", "created_at") || 0) - new Date(pick(left, "occurred_at", "created_at") || 0);
      return timeDifference || Number(pick(right, "id") || 0) - Number(pick(left, "id") || 0);
    });
    const latestEvent = orderedEvents[0];
    const latestEvidence = latestEvent && latestEvent.evidence && typeof latestEvent.evidence === "object" ? latestEvent.evidence : {};
    const phase = String(pick(exercise, "phase", "current_phase") || pick(result, "phase", "current_phase") || pick(evidence, "phase", "current_phase") || pick(latestEvidence, "phase", "current_phase") || pick(latestEvent, "phase", "to_state", "event_type") || recoveryExerciseState(exercise)).toLowerCase();
    const recognized = RECOVERY_PHASES.some((item) => item.aliases.includes(phase));
    if (!recoveryExerciseFailed(exercise) || recognized) return phase;
    for (const event of orderedEvents) {
      const eventEvidence = event && event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      const prior = String(pick(eventEvidence, "phase", "current_phase") || pick(event, "phase", "to_state", "event_type") || "").toLowerCase();
      if (RECOVERY_PHASES.some((item) => item.aliases.includes(prior))) return prior;
    }
    return "preflight";
  }

  function recoveryExerciseActive(exercise) {
    if (!exercise || pick(exercise, "finished_at")) return false;
    const value = recoveryExerciseState(exercise);
    if (RECOVERY_TERMINAL_STATES.has(value)) return false;
    return true;
  }

  function recoveryExerciseFailed(exercise) {
    return ["failed", "blocked", "interrupted", "cancelled", "canceled"].includes(recoveryExerciseState(exercise));
  }

  function recoveryExercisePassed(exercise) {
    return ["passed", "verified", "completed", "complete"].includes(recoveryExerciseState(exercise));
  }

  function recoveryProfileName(profile) {
    return String(pick(profile, "name") || "Unnamed recovery profile");
  }

  function recoveryExerciseProfileName(exercise) {
    const direct = pick(exercise, "profile_name", "expected_profile_name", "name");
    if (direct) return String(direct);
    const profileId = String(pick(exercise, "profile_id") || "");
    const profile = state.data.recoveryProfiles.find((item) => recordId(item) === profileId);
    return profile ? recoveryProfileName(profile) : "Recovery exercise";
  }

  function recoveryExerciseDetail(exercise) {
    const result = exercise && exercise.result && typeof exercise.result === "object" ? exercise.result : {};
    const evidence = result.evidence && typeof result.evidence === "object" ? result.evidence : {};
    const detail = pick(exercise, "failure_detail", "detail") || pick(result, "failure_detail", "detail", "message") || pick(evidence, "failure_detail", "detail", "message");
    if (detail && typeof detail === "object") return JSON.stringify(detail);
    return detail ? String(detail) : null;
  }

  function recoveryExerciseRecord(exercise) {
    if (!exercise) return null;
    const detail = state.data.recoveryExerciseDetails[recordId(exercise)];
    const detailedExercise = detail && (detail.exercise || detail.run || (recordId(detail) === recordId(exercise) ? detail : null));
    return detailedExercise && typeof detailedExercise === "object" ? detailedExercise : exercise;
  }

  function selectedRecoveryExercise() {
    const exercises = orderedRecoveryExercises();
    const selected = state.selectedRecoveryExerciseId && exercises.find((exercise) => recordId(exercise) === state.selectedRecoveryExerciseId);
    return recoveryExerciseRecord(selected || exercises.find(recoveryExerciseActive) || exercises[0] || null);
  }

  function systemFeatureEnabled(canonical, compatibilityAlias) {
    const current = pick(state.data.system, canonical);
    if (typeof current === "boolean") return current;
    return pick(state.data.system, compatibilityAlias) === true;
  }

  function recoveryLabEnabled() {
    return systemFeatureEnabled("native_backup_enabled", "lab_file_roundtrip_enabled");
  }

  function sameNullable(left, right) {
    return (left === undefined || left === null ? null : left) === (right === undefined || right === null ? null : right);
  }

  function detectedCartridgeId(drive) {
    const health = objectValue(drive, "health");
    return health.loaded_tape_identity_status === "known" && health.loaded_tape_identity_verified === true
      ? String(health.loaded_cartridge_id || "") : "";
  }

  function loadedPreparationMatches(drive, item) {
    if (!drive || !item || recoveryDriveSafetyBlocker(drive) || recoveryMediaSafetyBlocker(item)) return false;
    const id = recordId(item);
    const identity = "TS-PREP-V1-" + id;
    return Boolean(id) && detectedCartridgeId(drive) === id
      && drive.health.loaded_tape_volume_name === identity
      && loadedTapeGeneration(drive) === Number(item.media_generation)
      && item.health_status === "qualified_scratch" && item.identity_status === "reconciled"
      && item.on_tape_identity === identity;
  }

  function recoveryQualificationTupleMatches(run, drive, item) {
    if (!run || !drive || !item) return false;
    return String(pick(run, "drive_id") || "") === recordId(drive)
      && String(pick(run, "cartridge_id") || "") === recordId(item)
      && String(pick(run, "expected_stable_id") || "") === String(pick(drive, "stable_id") || "")
      && String(pick(run, "expected_path") || "") === String(pick(drive, "observed_path") || "")
      && sameNullable(run.expected_vendor, drive.vendor)
      && sameNullable(run.expected_model, drive.model)
      && sameNullable(run.expected_serial, drive.serial)
      && sameNullable(run.expected_wwn, drive.wwn)
      && sameNullable(run.expected_firmware, drive.firmware)
      && String(pick(run, "expected_cartridge_label") || "") === String(mediaName(item) || "")
      && sameNullable(run.expected_media_generation, item.media_generation)
      && sameNullable(run.expected_media_format, item.media_format)
      && pick(run, "engine_name") === "TapeScale Native"
      && pick(run, "engine_version") === "1"
      && pick(run, "test_kind") === "native_tape_test";
  }

  function recoveryQualificationMatches(run, drive, item) {
    if (!recoveryQualificationTupleMatches(run, drive, item) || !loadedPreparationMatches(drive, item)) return false;
    const latest = state.data.qualificationRuns
      .filter((candidate) => recoveryQualificationTupleMatches(candidate, drive, item))
      .sort((left, right) => {
        const timeDifference = new Date(pick(right, "created_at") || 0) - new Date(pick(left, "created_at") || 0);
        return timeDifference || recordId(right).localeCompare(recordId(left));
      })[0];
    return latest && recordId(latest) === recordId(run) && recoveryExerciseState(run) === "passed" && Boolean(pick(run, "finished_at"));
  }

  function recoveryDriveSafetyBlocker(drive) {
    const health = drive && drive.health && typeof drive.health === "object" ? drive.health : {};
    const observedAt = new Date(pick(drive, "last_observed_at") || 0).getTime();
    const current = Number.isFinite(observedAt) && Date.now() - observedAt <= 120000;
    const activeExercise = state.data.recoveryExercises.some((exercise) => recoveryExerciseActive(exercise) && (String(pick(exercise, "drive_id")) === recordId(drive) || String(pick(exercise, "expected_stable_id")) === String(pick(drive, "stable_id"))));
    if (activeExercise) return "A recovery exercise already owns this drive.";
    if (!current) return "The drive observation is stale.";
    if (health.present !== true || health.accessible !== true) return "The configured tape device is not accessible.";
    if (health.identity_verified !== true || health.identity_conflict === true) return "The stable SCSI identity is not safe.";
    if (drive.reconciled !== true) return "Trust the exact drive identity first.";
    if (!pick(drive, "observed_path") || pick(drive, "observed_path") !== pick(drive, "expected_path")) return "The current tape path does not match the trusted path.";
    if (health.motion_position_uncertain === true) return "The prior tape position is uncertain; reconcile the drive.";
    if (health.immediate_mode !== false || health.in_flight !== 0) return "Kernel tape I/O state is not safe.";
    if (health.medium_loaded !== true || health.ready !== true) return "Load the designated scratch cartridge and wait for ready.";
    return null;
  }

  function recoveryMediaSafetyBlocker(item) {
    const activeExercise = state.data.recoveryExercises.some((exercise) => recoveryExerciseActive(exercise) && String(pick(exercise, "cartridge_id")) === recordId(item));
    if (activeExercise) return "A recovery exercise already reserves this cartridge.";
    if (item.worm === true) return "WORM media cannot be used for this destructive lab exercise.";
    if (count(pick(item, "active_holds")) > 0) return "The cartridge has an active hold.";
    if (pick(item, "has_content") === true) return "The cartridge already contains a retained recovery point.";
    if (pick(item, "reserved_by")) return "The cartridge is reserved by another workflow.";
    if (["foreign", "mismatch"].includes(String(pick(item, "identity_status") || ""))) return "The cartridge identity is foreign or mismatched.";
    if (String(pick(item, "health_status") || "") === "write_unverified") return "A prior write is unverified; prepare the tape with the native qualification again.";
    return null;
  }

  function recoveryDriveBlocker(drive) {
    const safetyBlocker = recoveryDriveSafetyBlocker(drive);
    if (safetyBlocker) return safetyBlocker;
    const hasQualifiedPair = state.data.media.some((item) => recoveryMediaSafetyBlocker(item) === null && state.data.qualificationRuns.some((run) => recoveryQualificationMatches(run, drive, item)));
    return hasQualifiedPair ? null : "Prepare an eligible scratch cartridge with this exact drive first.";
  }

  function eligibleRecoveryDrives() {
    return state.data.drives.filter((drive) => recoveryDriveBlocker(drive) === null);
  }

  function recoveryMediaBlocker(item, drive) {
    const safetyBlocker = recoveryMediaSafetyBlocker(item);
    if (safetyBlocker) return safetyBlocker;
    const drives = drive ? [drive] : state.data.drives.filter((candidate) => recoveryDriveSafetyBlocker(candidate) === null);
    const passedQualification = drives.some((candidate) => state.data.qualificationRuns.some((run) => recoveryQualificationMatches(run, candidate, item)));
    return passedQualification ? null : "Prepare this exact drive and cartridge first.";
  }

  function eligibleRecoveryMedia(drive) {
    return state.data.media.filter((item) => recoveryMediaBlocker(item, drive) === null);
  }

  function renderRecoveryOverviewCallout() {
    if (!state.received.has("recoveryExercises") && state.errors.recoveryExercises) return "";
    const latest = recoveryExerciseRecord(orderedRecoveryExercises()[0]);
    if (!latest) {
      return '<section class="panel assurance-card section"><div><span class="lab-badge">G0.2 laboratory workflow</span><h2>Recovery assurance exercise</h2><p>No laboratory recovery exercise has been retained yet. This is separate from day-to-day backup operations.</p></div><a class="button button-small" href="#recovery-lab">Open recovery exercise</a></section>';
    }
    const stateValue = recoveryExerciseState(latest);
    const title = recoveryExercisePassed(latest) ? "A physical recovery exercise passed" : recoveryExerciseActive(latest) ? "Physical recovery exercise in progress" : "Review the latest recovery exercise";
    const detail = recoveryExerciseDetail(latest) || (recoveryExercisePassed(latest) ? "TapeScale retained the write, readback, isolated restore, and comparison evidence." : "Open the laboratory workflow for the exact phase and retained evidence.");
    return '<section class="panel assurance-card section ' + (recoveryExercisePassed(latest) ? "passed" : recoveryExerciseFailed(latest) ? "failed" : "") + '"><div><span class="lab-badge">G0.2 laboratory workflow</span><h2>' + esc(title) + '</h2><p>' + esc(detail) + '</p></div><a class="button button-small" href="#recovery-lab">Open ' + esc(human(stateValue)) + " run</a></section>";
  }

  function recoveryPhaseIndex(exercise) {
    if (recoveryExercisePassed(exercise)) return RECOVERY_PHASES.length - 1;
    const rawExplicit = recoveryEvidenceValue(exercise, "phase_index");
    const explicit = rawExplicit == null ? NaN : Number(rawExplicit);
    if (Number.isInteger(explicit) && explicit >= 0 && explicit < RECOVERY_PHASES.length) return explicit;
    const phase = recoveryExercisePhase(exercise);
    const index = RECOVERY_PHASES.findIndex((item) => item.aliases.includes(phase));
    return index >= 0 ? index : 0;
  }

  function renderRecoveryPhaseTrack(exercise) {
    const current = recoveryPhaseIndex(exercise);
    const passed = recoveryExercisePassed(exercise);
    const failed = recoveryExerciseFailed(exercise);
    return '<div class="phase-track recovery-phase-track" aria-label="Recovery exercise phases">' + RECOVERY_PHASES.map((phase, index) => {
      const phaseClass = passed || index < current ? " done" : index === current ? failed ? " failed" : " current" : "";
      const marker = passed || index < current ? "✓" : index + 1;
      return '<div class="phase' + phaseClass + '"' + (index === current && !passed ? ' aria-current="step"' : "") + '><span class="phase-marker">' + esc(marker) + '</span><strong>' + esc(phase.name) + '</strong><small>' + esc(phase.detail) + "</small></div>";
    }).join("") + "</div>";
  }

  function recoveryEvidenceValue(exercise, ...keys) {
    const result = exercise && exercise.result && typeof exercise.result === "object" ? exercise.result : {};
    const evidence = result.evidence && typeof result.evidence === "object" ? result.evidence : {};
    const direct = pick(exercise, ...keys);
    if (direct !== null) return direct;
    const resultValue = pick(result, ...keys);
    if (resultValue !== null) return resultValue;
    const resultEvidence = pick(evidence, ...keys);
    if (resultEvidence !== null) return resultEvidence;
    const detail = state.data.recoveryExerciseDetails[recordId(exercise)];
    const events = detail ? list(detail, "events").slice().reverse() : [];
    for (const event of events) {
      const eventEvidence = event && event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      const value = pick(eventEvidence, ...keys);
      if (value !== null) return value;
    }
    const artifacts = detail ? list(detail, "artifacts").slice().reverse() : [];
    for (const artifact of artifacts) {
      const metadata = artifact && artifact.metadata && typeof artifact.metadata === "object" ? artifact.metadata : {};
      const value = pick(metadata, ...keys);
      if (value !== null) return value;
    }
    return null;
  }

  function recoveryArtifactValue(exercise, kind, ...keys) {
    const detail = state.data.recoveryExerciseDetails[recordId(exercise)];
    const artifact = detail && list(detail, "artifacts").find((item) => pick(item, "artifact_kind", "kind") === kind);
    if (!artifact) return null;
    const metadata = artifact.metadata && typeof artifact.metadata === "object" ? artifact.metadata : {};
    return pick(metadata, ...keys) || pick(artifact, "sha256", "digest_sha256", "digest");
  }

  function renderRecoveryEvidence(exercise) {
    const sourceManifest = recoveryEvidenceValue(exercise, "source_manifest_sha256", "source_manifest_digest", "manifest_sha256") || recoveryArtifactValue(exercise, "source_manifest", "manifest_digest");
    const restoredManifest = recoveryEvidenceValue(exercise, "restored_manifest_sha256", "restore_manifest_digest") || recoveryArtifactValue(exercise, "restored_manifest", "manifest_digest");
    const evidence = [
      ["Source entries", recoveryEvidenceValue(exercise, "source_entry_count", "entry_count", "file_count")],
      ["Logical bytes", (() => { const value = recoveryEvidenceValue(exercise, "logical_bytes", "source_bytes"); return value == null ? null : bytes(value); })()],
      ["Source manifest", sourceManifest],
      ["Restored manifest", restoredManifest],
      ["Restore destination", recoveryEvidenceValue(exercise, "restore_destination", "restore_path", "restored_path")],
      ["Recovery point", recoveryEvidenceValue(exercise, "recovery_point_id")],
      ["Engine job", recoveryEvidenceValue(exercise, "engine_job_id", "bacula_job_id", "engine_operation_id", "backup_job_id")],
      ["Cartridge", pick(exercise, "expected_cartridge_label", "cartridge_label")]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "");
    if (!evidence.length) return '<p class="recovery-evidence-pending">Durable evidence will appear as each physical phase completes.</p>';
    return '<div class="recovery-evidence-grid">' + evidence.map(([name, value]) => '<div><span>' + esc(name) + '</span><strong' + (/manifest/i.test(name) ? ' class="digest-value"' : "") + '>' + esc(value) + "</strong></div>").join("") + "</div>";
  }

  function renderRecoveryEvents(exercise) {
    const detail = state.data.recoveryExerciseDetails[recordId(exercise)];
    const events = detail ? list(detail, "events") : [];
    const artifacts = detail ? list(detail, "artifacts") : [];
    let html = "";
    if (events.length) html += '<section class="panel section"><div class="panel-head"><div><h2>Durable activity</h2><p>Append-only phase and evidence history.</p></div></div><div class="panel-body"><ol class="timeline">' + events.map((event) => {
      const eventEvidence = event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      const detailText = pick(eventEvidence, "detail", "message", "path", "cartridge_label") || pick(event, "detail") || "Evidence recorded";
      return '<li class="timeline-item"><time class="timeline-time">' + esc(date(pick(event, "occurred_at", "created_at"))) + '</time><span class="timeline-marker" aria-hidden="true"></span><div class="timeline-copy"><strong>' + esc(human(pick(event, "event_type", "to_state", "phase") || "event")) + '</strong><span>' + esc(detailText) + "</span></div></li>";
    }).join("") + "</ol></div></section>";
    if (artifacts.length) html += '<section class="panel section"><div class="panel-head"><div><h2>Retained artifacts</h2><p>Content-addressed evidence produced by this run.</p></div></div><div class="panel-body"><ul class="detail-list recovery-artifact-list">' + artifacts.map((artifact) => {
      const name = human(pick(artifact, "artifact_kind", "kind") || "artifact");
      const digest = pick(artifact, "sha256", "digest_sha256", "digest");
      const location = pick(artifact, "storage_ref", "path", "location");
      const size = pick(artifact, "size_bytes");
      const description = [location, size == null ? null : bytes(size)].filter(Boolean).join(" · ");
      return '<li><span><strong>' + esc(name) + '</strong>' + (description ? '<small>' + esc(description) + "</small>" : "") + '</span><strong class="digest-value">' + esc(label(digest)) + "</strong></li>";
    }).join("") + "</ul></div></section>";
    return html;
  }

  function renderRecoveryExercise(exercise) {
    if (!exercise) return "";
    const stateValue = recoveryExerciseState(exercise);
    const detail = recoveryExerciseDetail(exercise);
    const profileName = recoveryExerciseProfileName(exercise);
    const terminal = recoveryExercisePassed(exercise) || recoveryExerciseFailed(exercise);
    const recoveryPointId = recoveryEvidenceValue(exercise, "recovery_point_id");
    const vaultAction = recoveryPointId ? '<button class="button button-small button-quiet" type="button" data-action="select-recovery-point" data-id="' + esc(recoveryPointId) + '">Open recovery point</button>' : "";
    const detailError = state.errors["recoveryExercise:" + recordId(exercise)];
    const progressRaw = recoveryEvidenceValue(exercise, "progress_percent", "percent_complete");
    const progressValue = progressRaw == null ? NaN : Number(progressRaw);
    let outcome = "";
    if (recoveryExercisePassed(exercise)) {
      outcome = '<div class="notice success"><span class="notice-icon" aria-hidden="true">✓</span><div class="notice-copy"><strong>Physical recovery exercise passed</strong><span>The full single-tape write was decoded from media, restored into isolation, and validated. This is retained G0.2 evidence, not production qualification.</span></div>' + vaultAction + "</div>";
    } else if (recoveryExerciseFailed(exercise)) {
      outcome = '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Recovery exercise ' + esc(stateValue) + '</strong><span>' + esc(detail || "Open the durable activity record for the exact terminal evidence.") + "</span></div></div>";
    } else {
      outcome = '<div class="notice info"><span class="notice-icon" aria-hidden="true">▶</span><div class="notice-copy"><strong>' + esc(human(recoveryExercisePhase(exercise))) + '</strong><span>' + esc(detail || "Keep the worker, source mount, tape drive, and isolated restore destination online.") + "</span></div></div>";
    }
    const progress = Number.isFinite(progressValue) && progressValue >= 0 && progressValue <= 100 ? '<div class="progress recovery-progress"><div class="progress-track"><div class="progress-value" style="width:' + progressValue + '%"></div></div><div class="progress-meta"><span>Reported progress</span><span>' + progressValue + "%</span></div></div>" : "";
    const detailFailure = detailError ? '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load retained run evidence</strong><span>' + esc(errorMessage(detailError)) + '</span></div><button class="button button-small" type="button" data-action="refresh">Retry</button></div>' : "";
    return '<section class="panel recovery-exercise-panel section"><div class="recovery-exercise-head"><div><span class="lab-badge">G0.2 · full · single tape · no encryption</span><h2>' + esc(profileName) + '</h2><p>Run ' + esc(recordId(exercise)) + " · " + esc(date(pick(exercise, "started_at", "created_at"))) + '</p></div>' + status(stateValue) + "</div>" + renderRecoveryPhaseTrack(exercise) + '<div class="panel-body recovery-exercise-body">' + detailFailure + outcome + renderBackupPreparationProgress({ state: stateValue, result: objectValue(exercise, "result") }) + renderBackupLiveThroughput({ state: stateValue, result: objectValue(exercise, "result") }) + progress + '<section class="recovery-evidence"><h3>' + (terminal ? "Retained result" : "Evidence so far") + "</h3>" + renderRecoveryEvidence(exercise) + "</section></div></section>" + renderRecoveryEvents(exercise);
  }

  function renderRecoveryLab() {
    const profiles = state.data.recoveryProfiles;
    const exercises = orderedRecoveryExercises();
    const active = exercises.find(recoveryExerciseActive);
    const drives = eligibleRecoveryDrives();
    const media = eligibleRecoveryMedia(drives[0]);
    const selected = selectedRecoveryExercise();
    const enabled = recoveryLabEnabled();
    const disabledReason = "The G0.2 recovery exercise is disabled in this deployment.";
    const createProfile = '<button class="button button-primary" type="button" data-action="open-recovery-profile"' + (!enabled ? ' disabled title="' + esc(disabledReason) + '"' : "") + '>Add source profile</button>';
    const blocker = !enabled ? disabledReason : active ? "A recovery exercise is already active." : !profiles.length ? "Create a source and restore profile first." : !drives.length ? "No exact native-qualified drive and scratch-cartridge pair is ready." : !media.length ? "No cartridge qualified with the selected ready drive is available." : null;
    const start = '<button class="button button-primary" type="button" data-action="open-recovery-run"' + (blocker ? ' disabled title="' + esc(blocker) + '"' : "") + '>Create recoverable tape</button>';
    let html = pageHead("Recovery exercise", "One guided physical write, readback, isolated restore, and manifest comparison.", refreshButton() + createProfile + start);
    html += noticeFor("recoveryProfiles") + noticeFor("recoveryExercises");
    if (!enabled) html += '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Native backup disabled</strong><span>Enable TAPESCALE_NATIVE_BACKUP_ENABLED on both the API and worker before creating backup profiles or destructive recovery exercises.</span></div></div>';
    html += '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>G0.2 laboratory path—not a production backup policy</strong><span>This workflow is full-only, one cartridge, prepared immutable fixture, and intentionally unencrypted. It destroys the selected scratch tape, then restores all captured content into the configured isolated destination. Incrementals, spanning, encryption, scheduling, and production qualification remain open.</span></div></div>';
    html += '<section class="recovery-hero section"><div class="recovery-hero-copy"><span class="lab-badge">Recoverability before convenience</span><h2>' + (exercises.length ? "Run another complete recovery proof" : "Create your first recoverable tape") + '</h2><p>TapeScale will not call a write successful until it can decode the physical tape, restore the fixture, and compare retained manifests.</p><div class="recovery-hero-actions">' + (profiles.length ? start : createProfile) + '</div></div><div class="recovery-constraints"><div><strong>1</strong><span>Prepared immutable source</span></div><div><strong>2</strong><span>Full write to one tape</span></div><div><strong>3</strong><span>Full isolated restore</span></div><div><strong>4</strong><span>Manifest match</span></div></div></section>';
    const profileSummary = profiles.length ? '<strong>' + esc(recoveryProfileName(profiles[0])) + '</strong><span>' + esc(label(pick(profiles[0], "source_subpath"))) + ' → ' + esc(label(pick(profiles[0], "restore_subpath"))) + "</span>" : '<strong>No profile</strong><span>Declare the prepared source and isolated restore subpaths.</span>';
    const driveSummary = drives.length ? '<strong>' + esc(label(pick(drives[0], "model", "stable_id"))) + '</strong><span>' + esc(label(pick(drives[0], "stable_id"))) + "</span>" : '<strong>Drive not ready</strong><span>' + esc(state.data.drives.length ? recoveryDriveBlocker(state.data.drives[0]) : "No configured SAS drive was reported.") + "</span>";
    const mediaSummary = media.length ? '<strong>' + esc(mediaName(media[0])) + '</strong><span>Available unprotected scratch cartridge</span>' : '<strong>No eligible tape</strong><span>Register or release an unprotected non-WORM cartridge.</span>';
    html += '<div class="recovery-readiness-grid section"><section class="panel recovery-ready-card ' + (profiles.length ? "ready" : "blocked") + '"><span class="recovery-ready-number">1</span><div><small>Source and destination</small>' + profileSummary + '</div></section><section class="panel recovery-ready-card ' + (drives.length ? "ready" : "blocked") + '"><span class="recovery-ready-number">2</span><div><small>Qualified hardware</small>' + driveSummary + '</div></section><section class="panel recovery-ready-card ' + (media.length ? "ready" : "blocked") + '"><span class="recovery-ready-number">3</span><div><small>Destructive media</small>' + mediaSummary + "</div></section></div>";
    if (selected) html += renderRecoveryExercise(selected);
    if (exercises.length) {
      const rows = exercises.map((exercise) => {
        const profile = recoveryExerciseProfileName(exercise);
        const detailText = recoveryExerciseDetail(exercise) || (recoveryExerciseActive(exercise) ? human(recoveryExercisePhase(exercise)) : "Retained evidence available");
        return '<tr class="row-action" tabindex="0" data-action="select-recovery-exercise" data-id="' + esc(recordId(exercise)) + '"><td class="primary-cell"><strong>' + esc(profile) + '</strong><small>' + esc(recordId(exercise)) + "</small></td><td>" + status(recoveryExerciseState(exercise)) + "</td>" + cell(pick(exercise, "expected_cartridge_label", "cartridge_label")) + cell(date(pick(exercise, "finished_at", "started_at", "created_at"))) + cell(detailText) + "</tr>";
      });
      html += '<section class="section"><div class="section-head"><div><h2>Recovery exercise history</h2><p>Every attempt remains visible, including blocked and failed runs.</p></div></div>' + table(["Profile", "State", "Cartridge", "Activity", "Result"], rows) + "</section>";
    }
    return html;
  }

  function movementState(movement) {
    return String(pick(movement, "state", "status") || "planned").toLowerCase();
  }

  function movementTerminal(movement) {
    return ["confirmed", "cancelled", "canceled"].includes(movementState(movement));
  }

  function movementOverdue(movement) {
    const due = new Date(pick(movement, "due_at") || 0).getTime();
    return movementState(movement) === "overdue" || (!movementTerminal(movement) && Number.isFinite(due) && due > 0 && due < Date.now());
  }

  function movementRouteId() {
    const parts = location.hash.slice(1).split("/");
    if (parts[0] !== "movements" || !parts[1]) return null;
    try {
      return decodeURIComponent(parts.slice(1).join("/"));
    } catch (_) {
      return null;
    }
  }

  function orderedMovements() {
    return state.data.movements.slice().sort((left, right) => {
      const leftTerminal = movementTerminal(left) ? 1 : 0;
      const rightTerminal = movementTerminal(right) ? 1 : 0;
      if (leftTerminal !== rightTerminal) return leftTerminal - rightTerminal;
      const dueDifference = new Date(pick(left, "due_at") || 0) - new Date(pick(right, "due_at") || 0);
      return dueDifference || new Date(pick(right, "updated_at", "created_at") || 0) - new Date(pick(left, "updated_at", "created_at") || 0);
    });
  }

  function selectedMovement() {
    const movements = orderedMovements();
    const requested = movementRouteId() || state.selectedMovementId;
    const selected = requested && movements.find((movement) => recordId(movement) === requested || String(pick(movement, "external_id")) === requested);
    const movement = selected || movements[0] || null;
    if (movement) state.selectedMovementId = recordId(movement);
    return movement;
  }

  function movementDetail(id) {
    return id ? state.data.movementDetails[id] || null : null;
  }

  async function loadMovementDetail(id, force) {
    if (!id || state.movementDetailLoading.has(id) || (!force && movementDetail(id))) return;
    const errorKey = "movement:" + id;
    state.movementDetailLoading.add(id);
    delete state.errors[errorKey];
    try {
      const payload = await request(endpoints.movements + "/" + encodeURIComponent(id));
      const detail = payload && payload.movement && typeof payload.movement === "object" ? payload.movement : payload;
      state.data.movementDetails[id] = detail && typeof detail === "object" ? detail : {};
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    } finally {
      state.movementDetailLoading.delete(id);
    }
    if (state.route === "movements" && recordId(selectedMovement()) === id) render();
  }

  async function selectMovement(id) {
    if (!id) return;
    state.selectedMovementId = id;
    const target = "#movements/" + encodeURIComponent(id);
    if (location.hash !== target) location.hash = target;
    else render();
    await loadMovementDetail(id);
  }

  function locationKind(locationRecord) {
    return String(pick(locationRecord, "kind") || "unknown").toLowerCase();
  }

  function renderCustodyLocations() {
    const locations = state.data.locations;
    const cards = locations.map((item) => {
      const details = item.details && typeof item.details === "object" ? item.details : {};
      const description = pick(details, "address", "description", "contact", "notes") || (locationKind(item) === "offsite" ? "Confirmed off-site custody destination" : "Physical custody location");
      return '<article class="custody-location"><span class="custody-location-icon" aria-hidden="true">' + (locationKind(item) === "offsite" ? "◇" : locationKind(item) === "in_transit" ? "→" : locationKind(item) === "unknown" ? "?" : "□") + '</span><div><small>' + esc(human(locationKind(item))) + '</small><strong>' + esc(label(pick(item, "name"))) + '</strong><span>' + esc(description) + "</span></div></article>";
    }).join("");
    return '<section class="panel custody-locations section"><div class="panel-head"><div><h2>Custody locations</h2><p>Only physical confirmations change a cartridge location.</p></div><button class="button button-small" type="button" data-action="add-location">Add location</button></div><div class="custody-location-grid">' + (cards || '<div class="vault-section-empty compact">Create an on-site or off-site location before planning routine movements.</div>') + "</div></section>";
  }

  function renderMovementTaskList(movements, selected) {
    return '<aside class="panel movement-task-panel"><div class="panel-head"><div><h2>Movement tasks</h2><p>' + movements.length + " retained task" + (movements.length === 1 ? "" : "s") + '</p></div></div><div class="task-list custody-task-list">' + movements.map((movement) => {
      const id = recordId(movement);
      const source = pick(movement, "source_name") || "Unknown / unlocated";
      const destination = pick(movement, "destination_name") || "Destination not reported";
      const mediaTotal = count(pick(movement, "media_total"));
      const confirmed = count(pick(movement, "media_confirmed"));
      return '<button class="movement-task' + (selected && id === recordId(selected) ? " active" : "") + (movementOverdue(movement) ? " overdue" : "") + '" type="button" data-action="select-movement" data-id="' + esc(id) + '"><span class="movement-task-head"><strong>' + esc(label(pick(movement, "external_id", "id"))) + '</strong>' + status(movementOverdue(movement) ? "overdue" : movementState(movement)) + '</span><small>' + esc(human(pick(movement, "kind") || "movement")) + " · due " + esc(date(pick(movement, "due_at"))) + '</small><span class="task-route">' + esc(source) + " → " + esc(destination) + '</span><span class="custody-task-progress"><i style="width:' + (mediaTotal ? Math.round(confirmed / mediaTotal * 100) : 0) + '%"></i></span><span class="custody-task-count">' + confirmed + " of " + mediaTotal + " at destination</span></button>";
    }).join("") + "</div></aside>";
  }

  function movementStageIndex(summary) {
    const stateValue = movementState(summary);
    if (stateValue === "confirmed") return 3;
    if (["departed", "partially_confirmed"].includes(stateValue)) return 2;
    if (["ready", "overdue"].includes(stateValue)) return 1;
    return 0;
  }

  function renderMovementStages(summary) {
    const current = movementStageIndex(summary);
    const steps = ["Planned", "Ready", "In transit", "Confirmed"];
    return '<div class="custody-stage" aria-label="Custody movement progress">' + steps.map((name, index) => '<div class="custody-step' + (index < current ? " done" : index === current ? " current" : "") + '"><span class="custody-dot" aria-hidden="true"></span><span>' + name + "</span></div>").join("") + "</div>";
  }

  function renderMovementReadiness(readiness) {
    if (!readiness || typeof readiness !== "object" || !Object.keys(readiness).length) return '<div class="vault-section-empty compact">No additional readiness declaration was returned.</div>';
    return '<div class="custody-readiness-grid">' + Object.entries(readiness).map(([key, value]) => {
      const passing = value === true || ["ready", "passed", "available", "complete"].includes(String(value).toLowerCase());
      const display = typeof value === "object" ? conciseEvidence(value) : value;
      return '<div class="readiness-item' + (passing ? "" : " blocked") + '"><span class="gate-icon" aria-hidden="true">' + (passing ? "✓" : "!") + '</span><div><strong>' + esc(human(key)) + '</strong><span>' + esc(display) + "</span></div></div>";
    }).join("") + "</div>";
  }

  function renderMovementMedia(detail, summary) {
    const media = detail ? list(detail, "media") : [];
    if (!media.length) return '<div class="vault-section-empty">No cartridge manifest was returned for this movement.</div>';
    const sourceUnknown = !pick(summary, "source_location_id");
    const hasTransit = Boolean(pick(summary, "transit_location_id"));
    return '<div class="custody-media"><div class="custody-media-head"><label><input type="checkbox" id="custody-select-all"> Select all actionable tapes</label><span>Check the exact physical labels in hand.</span></div><div class="custody-media-list">' + media.map((item) => {
      const stage = String(pick(item, "stage") || "planned").toLowerCase();
      const actionable = ["planned", "departed"].includes(stage);
      const location = pick(item, "confirmed_location_name") || "Unknown / unlocated";
      return '<label class="custody-media-row ' + esc(stage) + '"><input type="checkbox" name="movement_cartridge" value="' + esc(pick(item, "cartridge_id")) + '" data-label="' + esc(pick(item, "internal_label")) + '" data-stage="' + esc(stage) + '"' + (actionable ? "" : " disabled") + '><span class="custody-tape-glyph" aria-hidden="true">▦</span><span class="custody-media-copy"><strong>' + esc(label(pick(item, "internal_label"))) + '</strong><small>' + esc(pick(item, "barcode") ? "Barcode " + pick(item, "barcode") : "No barcode") + " · confirmed " + esc(location) + '</small></span>' + status(stage) + "</label>";
    }).join("") + '</div><div class="custody-confirm-actions" data-no-print><button class="button" type="button" data-action="confirm-custody" data-confirm-action="departure" data-id="' + esc(recordId(summary)) + '" disabled' + (sourceUnknown || !hasTransit ? " hidden" : "") + '>Confirm departure</button><button class="button" type="button" data-action="confirm-custody" data-confirm-action="arrival" data-id="' + esc(recordId(summary)) + '" disabled' + (!hasTransit ? " hidden" : "") + '>Confirm arrival</button><button class="button button-primary" type="button" data-action="confirm-custody" data-confirm-action="direct" data-id="' + esc(recordId(summary)) + '" disabled>Confirm direct handoff</button></div></div>';
  }

  function renderCustodyTimeline(events) {
    if (!events.length) return '<div class="vault-section-empty compact">No physical custody event has been appended yet.</div>';
    return '<ol class="custody-timeline">' + events.map((event) => {
      const corrected = pick(event, "corrects_event_id");
      const eventType = String(pick(event, "event_type") || "").toLowerCase();
      const route = [pick(event, "source_name"), pick(event, "destination_name")].filter(Boolean).join(" → ");
      const canCorrect = pick(event, "cartridge_id") && ["departure_confirmed", "arrival_confirmed", "direct_move_confirmed", "custody_corrected"].includes(eventType);
      return '<li><time>' + esc(date(pick(event, "occurred_at"))) + '</time><span class="custody-event-dot" aria-hidden="true"></span><div><div class="custody-event-head"><strong>' + esc(human(pick(event, "event_type") || "custody event")) + '</strong>' + (canCorrect ? '<button class="button button-small button-quiet" type="button" data-action="correct-custody" data-event-id="' + esc(recordId(event)) + '" data-cartridge-id="' + esc(pick(event, "cartridge_id")) + '">Append correction</button>' : "") + '</div><span>' + esc(label(pick(event, "internal_label"))) + (route ? " · " + esc(route) : "") + '</span><p>' + esc(pick(event, "note") || "No operator note") + "</p><small>Actor " + esc(label(pick(event, "actor_label"))) + (corrected ? " · corrects " + esc(corrected) : "") + "</small></div></li>";
    }).join("") + "</ol>";
  }

  function renderMovementDetail(summary) {
    const id = recordId(summary);
    const detail = movementDetail(id);
    const resolvedSummary = detail && detail.summary && typeof detail.summary === "object" ? detail.summary : summary;
    const events = detail ? list(detail, "custody_events") : [];
    const readiness = detail && detail.readiness && typeof detail.readiness === "object" ? detail.readiness : {};
    const error = state.errors["movement:" + id];
    const source = pick(resolvedSummary, "source_name") || "Unknown / unlocated";
    const destination = pick(resolvedSummary, "destination_name") || "Destination not reported";
    const transit = pick(resolvedSummary, "transit_name");
    const confirmed = count(pick(resolvedSummary, "media_confirmed"));
    const total = count(pick(resolvedSummary, "media_total"));
    const terminal = movementTerminal(resolvedSummary);
    let feedback = "";
    if (!detail && !error) feedback = '<div class="notice info custody-detail-feedback"><span class="notice-icon" aria-hidden="true">↻</span><div class="notice-copy"><strong>Loading custody manifest</strong><span>Fetching the exact cartridge stages and append-only physical history.</span></div></div>';
    if (error) feedback = '<div class="notice danger custody-detail-feedback"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load custody detail</strong><span>' + esc(errorMessage(error)) + '</span></div><button class="button button-small" data-action="retry-movement" data-id="' + esc(id) + '">Retry</button></div>';
    return '<article class="panel movement-detail custody-print-manifest"><header class="movement-hero"><div class="movement-hero-head"><div><span class="custody-kicker">' + esc(human(pick(resolvedSummary, "kind") || "movement")) + '</span><h2>' + esc(label(pick(resolvedSummary, "external_id", "id"))) + '</h2><code>' + esc(id) + '</code></div>' + status(movementOverdue(resolvedSummary) ? "overdue" : movementState(resolvedSummary)) + '</div><div class="movement-route"><div class="location-node"><span>Planned source</span><strong>' + esc(source) + '</strong></div><span class="movement-arrow" aria-hidden="true">→</span>' + (transit ? '<div class="location-node transit"><span>Transit</span><strong>' + esc(transit) + '</strong></div><span class="movement-arrow" aria-hidden="true">→</span>' : "") + '<div class="location-node"><span>Planned destination</span><strong>' + esc(destination) + '</strong></div></div><div class="movement-hero-meta"><span><small>Due</small><strong>' + esc(date(pick(resolvedSummary, "due_at"))) + '</strong></span><span><small>Confirmation version</small><strong>' + esc(label(pick(resolvedSummary, "confirmation_version"))) + '</strong></span><span><small>At destination</small><strong>' + confirmed + " / " + total + '</strong></span></div><div class="movement-detail-actions" data-no-print><button class="button button-small" type="button" data-action="print-movement-manifest">Print manifest</button><button class="button button-small button-danger" type="button" data-action="cancel-movement" data-id="' + esc(id) + '"' + (terminal ? " disabled" : "") + '>Cancel task</button></div></header><div class="custody-intent ' + (movementState(resolvedSummary) === "confirmed" ? "confirmed" : "planned") + '"><strong>' + (movementState(resolvedSummary) === "confirmed" ? "Physical custody confirmed" : "Movement intent only") + '</strong><span>' + (movementState(resolvedSummary) === "confirmed" ? "The selected cartridges have append-only arrival or direct-handoff evidence at the destination." : "This task reserves cartridges but does not change their confirmed location until an operator physically confirms them.") + "</span></div>" + renderMovementStages(resolvedSummary) + feedback + '<section class="custody-detail-section"><div class="vault-section-head"><div><h3>Exact cartridge checklist</h3><p>Partial confirmation is supported; unchecked tapes remain at their prior durable stage.</p></div><span>' + total + " tape" + (total === 1 ? "" : "s") + "</span></div>" + renderMovementMedia(detail, resolvedSummary) + '</section><section class="custody-detail-section"><div class="vault-section-head"><div><h3>Readiness declaration</h3><p>Planned prerequisites do not prove physical movement.</p></div></div>' + renderMovementReadiness(readiness) + '</section><section class="custody-detail-section"><div class="vault-section-head"><div><h3>Durable custody timeline</h3><p>Physical confirmations and corrections are append-only.</p></div><span>' + events.length + " event" + (events.length === 1 ? "" : "s") + "</span></div>" + renderCustodyTimeline(events) + "</section></article>";
  }

  function renderMovements() {
    const movements = orderedMovements();
    const selected = selectedMovement();
    const active = movements.filter((movement) => !movementTerminal(movement)).length;
    const overdue = movements.filter(movementOverdue).length;
    const inTransit = movements.reduce((sum, movement) => sum + count(pick(movement, "media_departed")), 0);
    const confirmed = movements.reduce((sum, movement) => sum + count(pick(movement, "media_confirmed")), 0);
    const canPlan = state.data.locations.some((item) => ["onsite", "offsite", "device"].includes(locationKind(item))) && state.data.media.length > 0;
    const actions = refreshButton() + '<button class="button" type="button" data-action="add-location">Add location</button><button class="button button-primary" type="button" data-action="plan-movement"' + (canPlan ? "" : ' disabled title="Create a destination location and register at least one cartridge first."') + '>Plan movement</button>';
    let html = pageHead("Off-site custody", "Plan cartridge movements, print exact manifests, and append physical handoff evidence without confusing intent for confirmed location.", actions) + noticeFor("locations") + noticeFor("movements") + noticeFor("media");
    html += '<section class="panel metric-strip custody-metrics"><div class="metric"><span>Active tasks</span><strong>' + active + '</strong><small>Planned or in progress</small></div><div class="metric"><span>Overdue</span><strong>' + overdue + '</strong><small>Still requires operator action</small></div><div class="metric"><span>In transit</span><strong>' + inTransit + '</strong><small>Departure confirmed only</small></div><div class="metric"><span>At destination</span><strong>' + confirmed + '</strong><small>Arrival or direct handoff confirmed</small></div></section>';
    html += renderCustodyLocations();
    if (!movements.length) return html + empty("No movement tasks", state.errors.movements ? "Custody tasks could not be loaded." : "Plan an off-site delivery, return, swap, recall, or direct onboarding for currently unlocated media.", canPlan ? '<button class="button button-primary" type="button" data-action="plan-movement">Plan first movement</button>' : '<button class="button" type="button" data-action="add-location">Create destination</button>');
    html += '<div class="movement-layout section">' + renderMovementTaskList(movements, selected) + renderMovementDetail(selected) + "</div>";
    const selectedId = recordId(selected);
    if (selectedId && !movementDetail(selectedId) && !state.movementDetailLoading.has(selectedId) && !state.errors["movement:" + selectedId]) window.setTimeout(() => loadMovementDetail(selectedId), 0);
    return html;
  }

  function renderDrives() {
    const motionEnabled = systemFeatureEnabled("tape_motion_enabled", "lab_tape_motion_enabled");
    const qualificationEnabled = systemFeatureEnabled("tape_preparation_enabled", "lab_tape_qualification_enabled");
    const initialize = '<button class="button button-danger" type="button" data-action="initialize-tape"' + (qualificationEnabled ? "" : ' disabled title="Enable attended tape setup first."') + '>Prepare tape</button>';
    let html = pageHead("Drives & libraries", "Hardware inventory returned by TapeScale.", refreshButton() + initialize) + noticeFor("drives");
    if (qualificationEnabled) {
      html += '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Destructive tape setup enabled</strong><span>Preparing a tape erases it, exercises the exact drive-and-tape pair, and verifies readback before backup use. Only empty, unprotected, non-WORM scratch media are eligible.</span></div></div>';
    }
    if (motionEnabled) {
      html += '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Manual scratch-media motion enabled</strong><span>Rewind and unload physically move tape. Linux can finalize a prior write with a filemark before moving it. Use designated scratch media only; this does not qualify the drive for backup.</span></div></div>';
    } else {
      html += '<div class="notice info"><span class="notice-icon" aria-hidden="true">i</span><div class="notice-copy"><strong>Manual scratch-media motion is disabled</strong><span>Rewind and Unload remain visible for discovered drives, but cannot run until the API and worker use TAPESCALE_TAPE_MOTION_ENABLED=true.</span></div></div>';
    }
    if (!state.data.drives.length) {
      const noDriveDetail = state.errors.drives ? "Drive and slot inventory could not be loaded." : "No SAS tape drive has been reported. Rewind and Unload appear after the worker discovers the exact mapped /dev/nstN device.";
      if (!state.data.slots.length) return html + empty("No hardware inventory", noDriveDetail);
      html += '<div class="notice info"><span class="notice-icon" aria-hidden="true">i</span><div class="notice-copy"><strong>No tape drive discovered</strong><span>' + esc(noDriveDetail) + "</span></div></div>";
    }
    if (state.data.drives.length) {
      const rows = state.data.drives.map((drive) => {
        const health = drive.health && typeof drive.health === "object" ? drive.health : {};
        const observedAt = new Date(pick(drive, "last_observed_at") || 0).getTime();
        const current = Number.isFinite(observedAt) && Date.now() - observedAt <= 120000;
        const operations = state.data.driveOperations
          .filter((operation) => String(pick(operation, "drive_id")) === recordId(drive))
          .sort((left, right) => new Date(pick(right, "created_at") || 0) - new Date(pick(left, "created_at") || 0));
        const latestOperation = operations[0] || null;
        const activeOperation = operations.find((operation) => ["queued", "running"].includes(String(pick(operation, "state"))));
        const qualificationRuns = state.data.qualificationRuns
          .filter((run) => String(pick(run, "drive_id")) === recordId(drive))
          .sort((left, right) => new Date(pick(right, "created_at") || 0) - new Date(pick(left, "created_at") || 0));
        const latestQualification = qualificationRuns[0] || null;
        const activeQualification = qualificationRuns.find((run) => ["queued", "running"].includes(String(pick(run, "state"))));
        const eligibleMedia = state.data.media.filter((item) => item.worm !== true && count(pick(item, "active_holds")) === 0 && pick(item, "has_content") !== true && !pick(item, "reserved_by") && !["foreign", "mismatch"].includes(String(pick(item, "identity_status") || "")));
        const canReconcile = current && !drive.reconciled && health.present === true && health.accessible === true && health.motion_position_uncertain !== true && health.immediate_mode === false && health.in_flight === 0 && health.identity_verified === true && health.identity_conflict !== true;
        const action = canReconcile ? '<button class="button button-small" type="button" data-action="reconcile-drive" data-id="' + esc(recordId(drive)) + '" data-stable-id="' + esc(pick(drive, "stable_id")) + '">Trust identity</button>' : status(drive.reconciled ? "reconciled" : "unreconciled");
        const access = current ? pick(health, "status") || pick(drive, "qualification_status") : "stale";
        const loadedIdentityStatus = String(pick(health, "loaded_tape_identity_status") || "").toLowerCase();
        const loadedIdentityLabel = pick(health, "loaded_cartridge_label", "loaded_tape_volume_name");
        const loadedTape = health.medium_loaded !== true
          ? status("none loaded")
          : loadedIdentityStatus === "known" && health.loaded_tape_identity_verified === true
            ? status("identified") + '<small class="drive-motion-reason">' + esc(label(loadedIdentityLabel)) + "</small>"
            : loadedIdentityStatus
              ? status(loadedIdentityStatus) + '<small class="drive-motion-reason">' + esc(loadedIdentityStatus === "unlabeled" ? "Prepare this blank or legacy tape once." : label(pick(health, "loaded_tape_probe_detail", "loaded_tape_volume_name"))) + "</small>"
              : status("reading ID");
        const motionBlocker = activeQualification ? "A destructive qualification run is already " + String(pick(activeQualification, "state") || "active") + "."
          : activeOperation ? "A tape motion request is already " + String(pick(activeOperation, "state") || "active") + "."
          : !motionEnabled ? "Manual scratch-media motion is disabled in this deployment."
            : !current ? "The drive observation is stale; refresh and wait for the worker."
              : health.present !== true ? "The configured tape device is not present."
                : health.accessible !== true ? "The worker cannot access the configured tape device."
                  : health.identity_verified !== true ? "The drive does not have a verified stable SCSI identity."
                    : health.identity_conflict === true ? "The stable identity is present at more than one configured path."
                      : health.motion_position_uncertain === true ? "A prior motion result requires fresh reconciliation."
                        : health.immediate_mode !== false ? "Kernel immediate tape motion is enabled or unknown."
                          : health.in_flight !== 0 ? "The kernel reports outstanding or unknown tape I/O."
                            : drive.reconciled !== true ? "Trust this exact drive identity before requesting tape motion."
                              : health.medium_loaded !== true ? "No cartridge is reported as loaded."
                                : health.ready !== true ? "The loaded tape drive is not ready."
                                  : null;
        const canMove = motionBlocker === null;
        let motion = motionEnabled ? status(activeOperation ? pick(activeOperation, "state") : health.medium_loaded === true ? "ready" : "no loaded tape") : status("disabled");
        if (latestOperation && !activeOperation) motion = status(pick(latestOperation, "state"));
        const disabled = canMove ? "" : ' disabled aria-disabled="true" title="' + esc(motionBlocker) + '"';
        const motionAttributes = ' data-action="drive-motion" data-id="' + esc(recordId(drive)) + '" data-stable-id="' + esc(pick(drive, "stable_id")) + '" data-drive-label="' + esc(pick(drive, "model", "observed_path", "stable_id")) + '"';
        motion += '<div class="drive-actions"><button class="button button-small button-quiet" type="button" data-motion="rewind"' + motionAttributes + disabled + '>Rewind</button><button class="button button-small" type="button" data-motion="unload"' + motionAttributes + disabled + '>Unload</button></div>';
        if (motionBlocker) motion += '<small class="drive-motion-reason">' + esc(motionBlocker) + "</small>";
        const qualificationBlocker = activeQualification ? "A qualification run is already " + String(pick(activeQualification, "state") || "active") + "."
          : activeOperation ? "A tape motion request is already active."
            : !qualificationEnabled ? "Destructive tape qualification is disabled in this deployment."
              : !current ? "The drive observation is stale; refresh and wait for the worker."
                : health.present !== true || health.accessible !== true ? "The configured tape device is not accessible."
                  : health.identity_verified !== true || health.identity_conflict === true ? "The stable drive identity is not safe."
                    : health.motion_position_uncertain === true ? "A prior result requires fresh drive reconciliation."
                      : health.immediate_mode !== false || health.in_flight !== 0 ? "Kernel tape I/O state is not safe."
                      : health.medium_loaded !== true || health.ready !== true ? "Load the designated scratch cartridge and wait for ready."
                            : !eligibleMedia.length ? "Register an unprotected, non-WORM scratch cartridge first."
                              : null;
        let qualification = status(latestQualification ? "native " + String(pick(latestQualification, "state")) : "not run");
        const qualificationDisabled = qualificationBlocker ? ' disabled aria-disabled="true" title="' + esc(qualificationBlocker) + '"' : "";
        qualification += '<div class="drive-actions"><button class="button button-small button-danger" type="button" data-action="open-qualification" data-id="' + esc(recordId(drive)) + '" data-stable-id="' + esc(pick(drive, "stable_id")) + '" data-drive-label="' + esc(pick(drive, "model", "observed_path", "stable_id")) + '"' + qualificationDisabled + '>Prepare tape</button></div>';
        qualification += '<small class="drive-motion-reason">Product gate: ' + esc(label(pick(drive, "qualification_status"))) + "." + (qualificationBlocker ? " " + esc(qualificationBlocker) : " This will destroy the selected tape.") + "</small>";
        return '<tr class="row-action" tabindex="0" data-action="open-record" data-kind="drives" data-id="' + esc(recordId(drive)) + '"><td class="primary-cell"><strong>' + esc(label(pick(drive, "stable_id", "name", "id", "device"))) + '</strong><small>' + esc(label(pick(drive, "model", "serial", "observed_path"))) + "</small></td>" + cell(pick(drive, "generation", "model")) + "<td>" + status(access) + "</td><td>" + loadedTape + "</td><td>" + qualification + "</td><td>" + action + "</td><td>" + motion + "</td></tr>";
      });
      html += table(["Drive", "Generation / model", "Access", "Loaded tape", "G0 evidence", "Drive identity", "Manual motion"], rows);
    }
    if (state.data.slots.length) {
      const rows = state.data.slots.map((slot) => "<tr>" + cell(pick(slot, "element_address", "name", "id", "slot")) + cell(pick(slot, "type", "kind")) + cell(pick(slot, "state", "status")) + cell(pick(slot, "observed_barcode", "media_label", "barcode", "cartridge")) + "</tr>");
      html += '<section class="section"><div class="section-head"><div><h2>Library slots</h2></div></div>' + table(["Slot", "Type", "Status", "Media"], rows) + "</section>";
    }
    return html;
  }

  function renderVerification() {
    const items = state.data.verification;
    let html = pageHead("Verification", "Verification evidence returned by TapeScale.", refreshButton()) + noticeFor("verification");
    if (!items.length) return html + empty("No verification records", state.errors.verification ? "Verification records could not be loaded." : "No verification work or evidence has been reported.");
    const rows = items.map((item) => {
      const pointId = pick(item, "recovery_point_id");
      const action = pointId ? 'data-action="select-recovery-point" data-id="' + esc(pointId) + '"' : 'data-action="open-record" data-kind="verification" data-id="' + esc(recordId(item)) + '"';
      return '<tr class="row-action" tabindex="0" ' + action + '><td class="primary-cell"><strong>' + esc(label(pick(item, "kind", "name", "id"))) + '</strong><small>' + esc(label(pick(item, "dataset_name", "media_label", "job_name", "source"))) + (pointId ? " · open recovery point" : "") + "</small></td><td>" + status(pick(item, "outcome", "state", "status", "result")) + "</td>" + cell(date(pick(item, "finished_at", "started_at", "completed_at", "updated_at", "time"))) + cell(pick(item, "detail", "message", "drive_stable_id")) + "</tr>";
    });
    return html + table(["Verification", "Status", "Activity", "Evidence"], rows);
  }

  function metadata(object, excluded) {
    if (!object || typeof object !== "object") return "";
    const skip = new Set(excluded || []);
    const entries = Object.entries(object).filter(([key, value]) => !skip.has(key) && !Array.isArray(value));
    if (!entries.length) return "";
    return entries.map(([key, value]) => {
      if (value && typeof value === "object") {
        const nested = Object.entries(value).map(([nestedKey, nestedValue]) => "<li><span>" + esc(human(nestedKey)) + "</span><strong>" + esc(label(nestedValue)) + "</strong></li>").join("");
        return '<section class="panel section"><div class="panel-head"><h2>' + esc(human(key)) + '</h2></div><div class="panel-body"><ul class="detail-list">' + nested + "</ul></div></section>";
      }
      return '<section class="panel section"><div class="panel-body"><strong>' + esc(human(key)) + ':</strong> ' + esc(label(value)) + "</div></section>";
    }).join("");
  }

  function renderPreflight() {
    const value = state.data.preflight;
    let html = noticeFor("preflight");
    if (!value) return html + empty("Preflight not available", state.errors.preflight ? "Preflight could not be loaded." : "No preflight result has been reported.");
    const checks = list(value, "checks");
    html += '<section class="panel"><div class="panel-head"><div><h2>Preflight</h2><p>' + esc(label(pick(value, "status"))) + (pick(value, "checked_at", "run_at", "runAt") ? " · " + esc(date(pick(value, "checked_at", "run_at", "runAt"))) : "") + "</p></div></div><div class=\"panel-body\">";
    if (!checks.length) return html + "<p>No preflight checks were returned.</p></div></section>";
    return html + '<div class="preflight-grid">' + checks.map((check) => '<div class="preflight-item"><span>' + status(pick(check, "state", "status")) + '</span><div><strong>' + esc(label(pick(check, "label", "name", "id"))) + '</strong><span>' + esc(label(pick(check, "detail", "message"))) + "</span></div></div>").join("") + "</div></div></section>";
  }

  function renderQualification() {
    const value = state.data.qualification;
    let html = noticeFor("qualification") + noticeFor("qualificationRuns");
    const runs = state.data.qualificationRuns;
    if (runs.length) html += qualificationRunNotice(runs[0]);
    if (!value || !Object.keys(value).length) {
      html += empty("Qualification metadata not available", state.errors.qualification ? "The qualification definition could not be loaded; durable run history is still shown below." : "No qualification definition has been reported; durable run history is still shown below.");
    } else {
      html += '<div class="notice warning"><span class="notice-icon" aria-hidden="true">i</span><div class="notice-copy"><strong>Hardware qualification is still specific</strong><span>A passing native preparation proves 256 KiB records, multiple tape files, rewind, full re-read, and TapeScale cartridge identity for this exact drive and scratch cartridge. It does not qualify every drive, tape generation, or failure mode.</span></div></div>';
      html += metadata(value, ["cases", "generations"]);
    }
    if (runs.length) {
      const rows = runs.map((run) => {
        const result = run.result && typeof run.result === "object" ? run.result : {};
        const evidence = result.evidence && typeof result.evidence === "object" ? result.evidence : {};
        const detail = pick(result, "detail") || pick(evidence, "detail") || (pick(run, "state") === "passed" ? "Native tape test passed and cleanup rewind established BOT" : null);
        return '<tr class="row-action" tabindex="0" data-action="open-record" data-kind="qualificationRuns" data-id="' + esc(recordId(run)) + '"><td class="primary-cell"><strong>' + esc(label(pick(run, "expected_cartridge_label"))) + '</strong><small>' + esc(label(pick(run, "engine_name"))) + " " + esc(label(pick(run, "engine_version"))) + "</small></td>" + cell(pick(run, "expected_stable_id")) + "<td>" + status(pick(run, "state")) + "</td>" + cell(date(pick(run, "finished_at", "started_at", "created_at"))) + cell(detail) + "</tr>";
      });
      html += '<section class="section"><div class="section-head"><div><h2>Physical qualification runs</h2><p>Durable, append-only evidence from the attended scratch-media harness.</p></div></div>' + table(["Scratch cartridge", "Drive", "Status", "Activity", "Evidence"], rows) + "</section>";
    } else {
      html += empty("No physical qualification runs", "Use Prepare tape on a ready drive after registering or selecting the loaded scratch cartridge.");
    }
    const cases = list(value, "cases");
    if (cases.length) {
      const rows = cases.map((item) => "<tr>" + cell(pick(item, "id", "name")) + "<td>" + status(pick(item, "status", "state")) + "</td>" + cell(pick(item, "reason", "detail")) + "</tr>");
      html += table(["Case", "Status", "Reason"], rows);
    }
    const generations = list(value, "generations");
    if (generations.length) {
      const rows = generations.map((item) => "<tr>" + cell(pick(item, "generation")) + cell(pick(item, "reads")) + cell(pick(item, "writes")) + "<td>" + status(pick(item, "physical")) + "</td></tr>");
      html += table(["Generation", "Reads", "Writes", "Physical qualification"], rows);
    }
    return html;
  }

  function renderInterface() {
    let html = noticeFor("system");
    if (!state.data.system) return html + empty("System metadata not available", state.errors.system ? "System metadata could not be loaded." : "The API has not reported system metadata.");
    return html + metadata(state.data.system);
  }

  function renderSettings() {
    const tabs = [
      ["preflight", "Preflight"],
      ["qualification", "Qualification"],
      ["interface", "System & API"]
    ];
    const nav = tabs.map(([id, name]) => '<button class="' + (state.settingsTab === id ? "active" : "") + '" type="button" data-action="settings-tab" data-tab="' + id + '">' + name + "</button>").join("");
    const body = state.settingsTab === "qualification" ? renderQualification() : state.settingsTab === "interface" ? renderInterface() : renderPreflight();
    return pageHead("System & qualification", "Configuration and evidence reported by TapeScale.", refreshButton()) + '<div class="settings-layout"><nav class="panel settings-nav" aria-label="Settings sections">' + nav + '</nav><div>' + body + "</div></div>";
  }

  function render() {
    state.route = routes.has(location.hash.slice(1).split("/")[0]) ? location.hash.slice(1).split("/")[0] : "overview";
    document.querySelectorAll("[data-route]").forEach((link) => {
      const active = link.dataset.route === state.route;
      link.classList.toggle("active", active);
      if (active) link.setAttribute("aria-current", "page");
      else link.removeAttribute("aria-current");
    });
    if (state.loading) {
      main.innerHTML = loading();
      return;
    }
    const renderers = {
      overview: renderOverview,
      "recovery-lab": renderRecoveryLab,
      jobs: renderJobs,
      restore: renderRestore,
      movements: renderMovements,
      tapes: renderMedia,
      drives: renderDrives,
      verification: renderVerification,
      settings: renderSettings
    };
    main.innerHTML = renderers[state.route]();
    const routeTitle = state.route === "jobs" ? "Backup Center" : state.route === "recovery-lab" ? "Recovery exercise" : human(state.route);
    document.title = routeTitle + " · TapeScale Alpha";
  }

  function findRecord(kind, id) {
    const records = state.data[kind] || [];
    return Array.isArray(records) ? records.find((record) => recordId(record) === id) : null;
  }

  function renderRecordDrawer(kind, id, record, events) {
    if (!record) return;
    const title = pick(record, "name", "internal_label", "external_id", "stable_id", "label", "id", "job_id") || human(kind);
    const rows = Object.entries(record)
      .map(([key, value]) => "<li><span>" + esc(human(key)) + "</span><strong>" + esc(value && typeof value === "object" ? JSON.stringify(value) : label(value)) + "</strong></li>")
      .join("");
    const history = Array.isArray(events) && events.length ? '<section class="drawer-section"><h3>Append-only events</h3><ol class="event-list">' + events.map((event) => {
      const evidence = event.evidence && typeof event.evidence === "object" ? event.evidence : {};
      return "<li><span>" + status(pick(event, "event_type")) + "</span><div><strong>" + esc(date(pick(event, "occurred_at"))) + "</strong><small>" + esc(label(pick(evidence, "detail", "path", "cartridge_label"))) + "</small></div></li>";
    }).join("") + "</ol></section>" : "";
    drawerLayer.innerHTML = '<aside class="drawer" role="dialog" aria-modal="true" aria-labelledby="drawer-title"><div class="drawer-head"><h2 id="drawer-title">' + esc(title) + '</h2><button class="icon-button" type="button" data-action="close-drawer" aria-label="Close">&times;</button></div><div class="drawer-body"><ul class="detail-list">' + rows + "</ul>" + history + "</div></aside>";
    drawerLayer.dataset.recordKey = kind + ":" + id;
    drawerLayer.hidden = false;
  }

  async function openRecord(kind, id) {
    const record = findRecord(kind, id);
    if (!record) return;
    renderRecordDrawer(kind, id, record, null);
    if (kind !== "qualificationRuns") return;
    try {
      const detail = await request(endpoints.qualificationRuns + "/" + encodeURIComponent(id));
      if (drawerLayer.hidden || drawerLayer.dataset.recordKey !== kind + ":" + id) return;
      renderRecordDrawer(kind, id, pick(detail, "run") || record, list(detail, "events"));
    } catch (error) {
      if (!drawerLayer.hidden && drawerLayer.dataset.recordKey === kind + ":" + id) toast("Could not load qualification events", errorMessage(error));
    }
  }

  function closeDrawer() {
    drawerLayer.hidden = true;
    drawerLayer.innerHTML = "";
    delete drawerLayer.dataset.recordKey;
  }

  function openModal(title, body, footer) {
    if (modalLayer.hidden) {
      modalReturnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    }
    modalLayer.innerHTML = '<section class="modal" role="dialog" aria-modal="true" aria-labelledby="modal-title"><div class="modal-head"><h2 id="modal-title">' + esc(title) + '</h2><button class="icon-button" type="button" data-action="close-modal" aria-label="Close">&times;</button></div><div class="modal-body">' + body + '</div>' + (footer ? '<div class="modal-foot">' + footer + "</div>" : "") + "</section>";
    modalLayer.hidden = false;
    shell.setAttribute("inert", "");
    drawerLayer.setAttribute("inert", "");
    const initialFocus = modalLayer.querySelector("[autofocus], input:not([type='hidden']):not([disabled]), select:not([disabled]), textarea:not([disabled]), button:not([disabled]), a[href], [tabindex]:not([tabindex='-1'])");
    if (initialFocus) initialFocus.focus();
  }

  function closeModal(preserveBackupSetup) {
    if (modalLayer.hidden) return;
    state.backupReadinessModalToken += 1;
    state.restoreMediaModalToken += 1;
    if (preserveBackupSetup !== true && modalLayer.querySelector("#tape-initialize-form")) state.pendingBackupSetup = null;
    modalLayer.hidden = true;
    modalLayer.innerHTML = "";
    shell.removeAttribute("inert");
    drawerLayer.removeAttribute("inert");
    const returnFocus = modalReturnFocus;
    modalReturnFocus = null;
    if (returnFocus && returnFocus.isConnected && typeof returnFocus.focus === "function") returnFocus.focus();
  }

  function recoveryPointPlanDraft(point, selection) {
    const id = recordId(point);
    if (state.restorePlanDrafts[id]) {
      return selection ? Object.assign({}, state.restorePlanDrafts[id], { selection }) : state.restorePlanDrafts[id];
    }
    const representation = recoveryPointRepresentation(point);
    const dataset = String(pick(point, "dataset_name", "source", "dataset") || "recovery");
    const slug = dataset.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "").slice(0, 48) || "recovery";
    const recoveryTime = new Date(pick(point, "recovery_time", "created_at") || Date.now());
    const stamp = Number.isNaN(recoveryTime.getTime()) ? "restore" : recoveryTime.toISOString().slice(0, 10);
    const logicalBytes = Number(recoveryPointLogicalBytes(point));
    return {
      recovery_point_id: id,
      mode: representation === "native_zfs" ? "native_dataset" : "file_archive",
      selection: selection || { kind: "complete_point", paths: [] },
      destination: "restores/" + stamp + "-" + slug,
      conflict_policy: "skip",
      key_available: !pick(point, "key_lineage_id"),
      key_recovery_package_tested: !pick(point, "key_lineage_id"),
      destination_approved: true,
      is_new_destination: true,
      conflicts_found: 0,
      acl_semantics_supported: true,
      identity_mapping_complete: true,
      estimated_required_bytes: Number.isFinite(logicalBytes) && logicalBytes >= 0 ? logicalBytes : null,
      available_bytes: null,
      required_free_reserve_bytes: 0,
      administrator_reauthenticated: false,
      destructive_preview_accepted: false,
      automatic_publication_requested: false
    };
  }

  function checked(value) {
    return value ? " checked" : "";
  }

  function selectedOption(actual, expected) {
    return actual === expected ? " selected" : "";
  }

  function openRestorePlan(id, selection) {
    const summary = state.data.recoveryPoints.find((point) => recordId(point) === id);
    if (!summary) return;
    const detail = recoveryPointDetail(id);
    const point = detail && detail.recovery_point && typeof detail.recovery_point === "object" ? detail.recovery_point : summary;
    const requestedSelection = selection || { kind: "complete_point", paths: [] };
    if (!detail || recoveryPointState(point) !== "verified") {
      toast("Recovery point unavailable", "Refresh the selected recovery point to check its verification record.");
      return;
    }
    if (nativeRestoreSupported(point)) {
      if (requestedSelection.kind === "selected_paths" && (!requestedSelection.paths?.length || !recoveryFileSelectionCapabilities(id).supported)) return;
      openNativeRestore(point, requestedSelection.paths);
      return;
    }
    const draft = recoveryPointPlanDraft(point, requestedSelection);
    if (requestedSelection.kind === "selected_paths") draft.mode = "file_archive";
    state.restorePlanDrafts[id] = draft;
    const media = recoveryPointVolumes(detail, point).map(volumeLabel);
    const keyLineage = pick(point, "key_lineage_id");
    const body = '<form id="restore-plan-form" data-recovery-point-id="' + esc(id) + '"><div class="restore-plan-banner"><span aria-hidden="true">◇</span><div><strong>Generate a readiness plan</strong><p>This evaluates durable catalog evidence and your destination assessment. It cannot read tape or restore data. When execution is explicitly offered, this Alpha restores the complete supported Full point across the server-returned ordered tape set.</p></div></div><div class="restore-plan-point"><div><small>Recovery point</small><strong>' + esc(label(pick(point, "dataset_name", "source", "dataset"))) + '</strong><code>' + esc(id) + '</code></div>' + status(recoveryPointState(point)) + '</div><div class="restore-plan-media"><span>Required media</span><strong>' + esc(media.length ? media.join(" → ") : "No ordered media returned") + '</strong></div><div class="form-grid restore-plan-fields"><div class="form-field"><label for="restore-plan-mode">Recovery mode</label><select class="select" id="restore-plan-mode" name="mode"><option value="file_archive"' + selectedOption(draft.mode, "file_archive") + '>File archive</option><option value="native_dataset"' + selectedOption(draft.mode, "native_dataset") + '>Native ZFS dataset</option><option value="files_from_native"' + selectedOption(draft.mode, "files_from_native") + '>Files from native stream</option></select><small>Native extraction may require temporary staging capacity.</small></div><div class="form-field"><label for="restore-conflict-policy">Existing-file behavior</label><select class="select" id="restore-conflict-policy" name="conflict_policy"><option value="skip"' + selectedOption(draft.conflict_policy, "skip") + '>Skip conflicts (safe default)</option><option value="rename"' + selectedOption(draft.conflict_policy, "rename") + '>Rename recovered files</option><option value="replace"' + selectedOption(draft.conflict_policy, "replace") + '>Replace existing data</option></select><small>Replacement stays blocked without administrator reauthentication and a destructive preview.</small></div><div class="form-field full"><label for="restore-destination">Destination inside the configured recovery root</label><input class="input input-mono" id="restore-destination" name="destination" value="' + esc(draft.destination) + '" maxlength="512" required placeholder="restores/2026-11-12-dataset"><small>Use a contained relative path. Absolute paths and parent traversal are rejected.</small></div><div class="form-field"><label for="restore-available-bytes">Available destination bytes</label><input class="input input-mono" id="restore-available-bytes" name="available_bytes" type="number" min="0" step="1" value="' + esc(draft.available_bytes == null ? "" : draft.available_bytes) + '" placeholder="Optional"><small>Leave blank to retain an explicit capacity-estimate warning.</small></div><div class="form-field"><label for="restore-reserve-bytes">Required free-space reserve</label><input class="input input-mono" id="restore-reserve-bytes" name="required_free_reserve_bytes" type="number" min="0" step="1" value="' + esc(draft.required_free_reserve_bytes) + '"><small>Logical recovery estimate: ' + esc(draft.estimated_required_bytes == null ? "not reported" : bytes(draft.estimated_required_bytes)) + '.</small></div><div class="form-field full"><fieldset class="restore-assessment"><legend>Destination assessment</legend><label class="check-option"><input type="checkbox" name="is_new_destination"' + checked(draft.is_new_destination) + '> This is a new, isolated destination.</label><label class="check-option"><input type="checkbox" name="destination_approved"' + checked(draft.destination_approved) + '> The path is inside the approved recovery area.</label><label class="check-option"><input type="checkbox" name="acl_semantics_supported"' + checked(draft.acl_semantics_supported) + '> The destination preserves the required ACL and metadata semantics.</label><label class="check-option"><input type="checkbox" name="identity_mapping_complete"' + checked(draft.identity_mapping_complete) + '> User and group identity mapping has been reviewed.</label>' + (keyLineage ? '<label class="check-option"><input type="checkbox" name="key_available"' + checked(draft.key_available) + '> Required key lineage <code>' + esc(keyLineage) + '</code> is available.</label><label class="check-option"><input type="checkbox" name="key_recovery_package_tested"' + checked(draft.key_recovery_package_tested) + '> The independent key recovery package has been tested.</label>' : '<div class="restore-no-key"><span aria-hidden="true">✓</span>No encryption key lineage is recorded for this point.</div>') + '</fieldset></div></div><div class="notice warning restore-replace-warning" id="restore-replace-warning"' + (draft.conflict_policy === "replace" ? "" : " hidden") + '><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Replacement cannot be authorized here</strong><span>The resulting plan will retain reauthentication and destructive-preview blockers. This form never executes the replacement.</span></div></div><p class="notice danger" id="restore-plan-error" hidden></p><div class="modal-foot restore-plan-submit"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Generate readiness plan</button></div></form>';
    const selectedPaths = draft.selection && draft.selection.kind === "selected_paths" && Array.isArray(draft.selection.paths) ? draft.selection.paths : [];
    const scopeMarkup = '<section class="restore-plan-scope" aria-label="Planned restore scope"><div><span>Restore scope</span><strong>' + (selectedPaths.length ? esc(selectedPaths.length) + " selected path" + (selectedPaths.length === 1 ? "" : "s") : "Complete recovery point") + '</strong><small>' + (selectedPaths.length ? "Folders recursively include everything beneath them." : "Every retained entry in this recovery point.") + '</small></div>' + (selectedPaths.length ? '<ul>' + selectedPaths.map((path) => '<li><code>' + esc(path) + "</code></li>").join("") + "</ul>" : "") + "</section>";
    const scopedBody = body
      .replace("this Alpha restores the complete supported Full point", selectedPaths.length ? "this Alpha restores the server-normalized selected paths only when this is a single-tape recovery point" : "this Alpha restores the complete supported Full point")
      .replace('<option value="native_dataset"', selectedPaths.length ? '<option value="native_dataset" disabled' : '<option value="native_dataset"')
      .replace('<option value="files_from_native"', selectedPaths.length ? '<option value="files_from_native" disabled' : '<option value="files_from_native"')
      .replace('<div class="restore-plan-media">', scopeMarkup + '<div class="restore-plan-media">');
    openModal(selectedPaths.length ? "Plan selected restore" : "Plan a complete restore", scopedBody);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("restore-plan-modal");
    const destination = document.querySelector("#restore-destination");
    if (destination) destination.focus();
  }

  function optionalFormNumber(values, name) {
    const raw = String(values.get(name) || "").trim();
    if (!raw) return null;
    const value = Number(raw);
    return Number.isFinite(value) && value >= 0 ? value : null;
  }

  function planIssueText(issue) {
    if (issue == null) return "Unspecified prerequisite";
    if (typeof issue === "string") return human(issue.replace(/([a-z])([A-Z])/g, "$1_$2"));
    if (typeof issue !== "object") return String(issue);
    const code = pick(issue, "code", "kind", "type", "name", "blocker", "warning");
    const detail = pick(issue, "detail", "message", "reason", "tape_id", "key_id", "dependency_id");
    if (code && detail) return human(String(code).replace(/([a-z])([A-Z])/g, "$1_$2")) + ": " + detail;
    if (code) return human(String(code).replace(/([a-z])([A-Z])/g, "$1_$2"));
    const entries = Object.entries(issue).filter(([, value]) => value !== null && value !== undefined);
    if (entries.length === 1) {
      const [key, value] = entries[0];
      return human(key.replace(/([a-z])([A-Z])/g, "$1_$2")) + (value === true ? "" : ": " + (typeof value === "object" ? JSON.stringify(value) : value));
    }
    return conciseEvidence(issue);
  }

  function planArray(plan, ...keys) {
    const value = pick(plan, ...keys);
    return Array.isArray(value) ? value : [];
  }

  function renderPlanRequirements(title, values, emptyText) {
    return '<section class="restore-result-section"><h3>' + esc(title) + '</h3>' + (values.length ? '<ul class="restore-result-list">' + values.map((value) => '<li>' + esc(typeof value === "object" ? planIssueText(value) : value) + "</li>").join("") + "</ul>" : '<p class="restore-result-empty">' + esc(emptyText) + "</p>") + "</section>";
  }

  function planObjectFacts(value) {
    if (!value || typeof value !== "object") return [];
    return Object.entries(value)
      .filter(([, item]) => item !== null && item !== undefined && item !== "" && !Array.isArray(item))
      .map(([key, item]) => human(key) + ": " + (typeof item === "object" ? conciseEvidence(item) : item));
  }

  function restorePlanExecution(plan) {
    const value = pick(plan, "execution", "rehearsal_execution");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  }

  function restorePlanSelection(plan) {
    const execution = restorePlanExecution(plan);
    const value = pick(plan, "selection", "restore_selection") || pick(execution, "selection", "restore_selection");
    const selection = value && typeof value === "object" && !Array.isArray(value) ? value : {};
    const kind = String(pick(selection, "kind") || "complete_point");
    const normalized = arrayValue(selection, "normalized_paths", "paths", "requested_paths").map(String);
    const summary = selection.summary && typeof selection.summary === "object" ? selection.summary : {};
    return {
      kind,
      paths: kind === "selected_paths" ? normalized : [],
      summary,
      manifestDigest: pick(selection, "manifest_digest"),
      selectedManifestDigest: pick(selection, "selected_manifest_digest"),
      selectionHash: pick(selection, "selection_hash", "sha256", "digest") || pick(execution, "selection_hash")
    };
  }

  function restorePlanHasSelectedScope(plan) {
    return restorePlanSelection(plan).kind === "selected_paths";
  }

  function restorePlanTapes(plan) {
    const direct = planArray(plan, "required_tape_ids", "required_tapes", "tapes");
    return direct.length ? direct : planArray(restorePlanExecution(plan), "required_tape_ids", "required_tapes", "tapes");
  }

  function restorePlanMultiVolumeSupported(plan) {
    const execution = restorePlanExecution(plan);
    const tapes = restorePlanTapes(plan);
    const declaredCount = Number(pick(execution, "volume_count"));
    return tapes.length > 1 && pick(execution, "multi_volume") === true && Number.isInteger(declaredCount) && declaredCount === tapes.length;
  }

  function restorePlanVolumeContractReady(plan) {
    const tapes = restorePlanTapes(plan);
    return tapes.length === 1 || restorePlanMultiVolumeSupported(plan);
  }

  function renderRestorePlanTapeSequence(tapes, currentOrder) {
    if (!tapes.length) return "";
    return '<div class="backup-volume-plan restore-volume-plan"><span>Exact ordered restore media</span><ol>' + tapes.map((tape, index) => {
      const sequence = index + 1;
      return '<li class="' + (sequence === currentOrder ? "current" : "pending") + '"' + (sequence === currentOrder ? ' aria-current="step"' : "") + '><span class="restore-volume-marker">' + esc(sequence) + '</span><span><strong>Tape ' + esc(sequence) + '</strong><code>' + esc(tape) + '</code><small>' + (sequence === currentOrder ? "Load to start" : "Requested during restore") + "</small></span></li>";
    }).join("") + "</ol></div>";
  }

  function restorePlanDrives(plan) {
    const execution = restorePlanExecution(plan);
    const drives = arrayValue(execution, "compatible_drives", "eligible_drives", "drives");
    return drives.length ? drives : planArray(plan, "execution_drives", "compatible_drives", "eligible_drives");
  }

  function restorePlanConfirmation(plan) {
    const planId = pick(plan, "id", "plan_id");
    return String(pick(restorePlanExecution(plan), "confirmation", "confirmation_phrase") || pick(plan, "confirmation", "confirmation_phrase") || (planId ? "RESTORE PLAN " + planId + " TO ISOLATED DESTINATION" : ""));
  }

  function renderRestorePlanResult(plan, point) {
    const ready = plan && plan.ready === true;
    const blockers = planArray(plan, "blockers");
    const warnings = planArray(plan, "warnings");
    const tapes = restorePlanTapes(plan);
    const selection = restorePlanSelection(plan);
    const selectedScope = selection.kind === "selected_paths";
    const selectedEntryCount = pick(selection.summary, "entry_count", "entries");
    const selectedFileCount = pick(selection.summary, "file_count", "files");
    const selectedLogicalBytes = pick(selection.summary, "logical_bytes", "bytes");
    const multiVolume = tapes.length > 1;
    const volumeContractReady = restorePlanVolumeContractReady(plan);
    const dependencies = planArray(plan, "dependency_chain", "required_dependencies", "dependencies");
    const keys = planArray(plan, "required_key_ids", "required_keys", "keys");
    const verification = planArray(plan, "verification_prerequisites");
    const destination = planObjectFacts(pick(plan, "destination"));
    const estimates = planObjectFacts(pick(plan, "estimates"));
    const planId = pick(plan, "id", "plan_id");
    const previewHash = pick(plan, "preview_hash", "sha256", "digest");
    const expiresAt = pick(plan, "expires_at");
    const execution = restorePlanExecution(plan);
    const nativeRestorePending = pick(execution, "native_restore_pending") === true || pick(execution, "availability") === "pending_native_restore";
    const executionOffered = pick(plan, "execution_supported") === true;
    const selectedMultiVolume = selectedScope && multiVolume;
    const executionSupported = ready && executionOffered && volumeContractReady && !selectedMultiVolume;
    const executionDrives = restorePlanDrives(plan);
    const resultNotice = ready
      ? '<div class="restore-result-hero ready"><span aria-hidden="true">✓</span><div><small>Readiness result</small><h3>' + (nativeRestorePending ? "Offline recovery available · console restore pending" : "Prerequisites satisfied") + '</h3><p>' + (nativeRestorePending ? "Use the independent tapescale-recovery utility on a recovery host. This console retains the plan and evidence but will not dispatch native extraction yet." : executionSupported ? "This supported verified Full recovery point can advance to an attended " + (multiVolume ? tapes.length + "-tape" : "single-tape") + " Restore run." : "The plan is ready for review, but the server did not offer a matching attended execution contract for this ordered media set.") + '</p></div></div>'
      : '<div class="restore-result-hero blocked"><span aria-hidden="true">!</span><div><small>Readiness result</small><h3>Restore remains blocked</h3><p>' + blockers.length + " prerequisite" + (blockers.length === 1 ? "" : "s") + " must be resolved before any execution workflow.</p></div></div>";
    const facts = [
      ["Plan ID", planId],
      ["Preview SHA-256", previewHash],
      ["Generated", date(pick(plan, "created_at", "generated_at"))],
      ["Expires", date(expiresAt)],
      ["Plan status", pick(plan, "status")],
      ["Recovery point", recordId(point)],
      ["Restore scope", selectedScope ? selection.paths.length + " selected path" + (selection.paths.length === 1 ? "" : "s") : "Complete recovery point"],
      ["Selected entries", selectedScope && selectedEntryCount != null ? selectedEntryCount : null],
      ["Selected files", selectedScope && selectedFileCount != null ? selectedFileCount : null],
      ["Selected logical size", selectedScope && selectedLogicalBytes != null ? bytes(selectedLogicalBytes) : null],
      ["Selection SHA-256", selectedScope ? selection.selectionHash : null],
      ["Source manifest", selectedScope ? selection.manifestDigest : null],
      ["Selected content manifest", selectedScope ? selection.selectedManifestDigest : null],
      ["Restore media", tapes.length ? tapes.length + " ordered tape" + (tapes.length === 1 ? "" : "s") : null]
    ].filter((item) => item[1] !== null && item[1] !== undefined && item[1] !== "Not reported");
    const executionDetail = selectedMultiVolume
      ? "Selected-path execution requires a single-volume recovery point in this Alpha. Use a complete-point restore for this multi-tape point."
      : executionOffered && !volumeContractReady
      ? "The server did not bind this multi-tape plan to both multi_volume=true and an exact matching volume_count. Generate a fresh plan before loading media."
      : pick(plan, "execution_detail") || (ready ? "This recovery format is not supported by the attended Restore run worker." : "Resolve every planning blocker and generate a fresh plan.");
    const mediaInstructions = multiVolume
      ? "Load tape 1 to start. TapeScale will pause durably at each media boundary and name the exact next cartridge before the same compatible legacy restore job continues."
      : "Load the one retained cartridge to start and keep it in the selected drive until the read completes.";
    const executionAction = executionSupported
      ? '<section class="restore-execution-offer"><div><span class="lab-badge">Alpha · attended ' + (multiVolume ? "multi-tape" : "single-tape") + ' Restore run</span><h3>' + (selectedScope ? "Restore the selected content" : "Restore this complete recovery point") + '</h3><p>' + esc(mediaInstructions) + ' TapeScale writes only beneath the isolated destination and verifies ' + (selectedScope ? "the server-normalized selected scope" : "the complete restored manifest") + '. Encrypted recovery points and clean-catalog recovery remain unavailable.</p>' + renderRestorePlanTapeSequence(tapes, 1) + '</div><button class="button button-primary" type="button" data-action="open-restore-rehearsal" data-plan-id="' + esc(planId) + '">Start Restore run</button></section>'
      : '<div class="notice info"><span class="notice-icon" aria-hidden="true">i</span><div class="notice-copy"><strong>' + (nativeRestorePending ? "Use tapescale-recovery offline; console restore pending" : ready ? "This ready plan remains planning-only" : "Execution remains blocked") + '</strong><span>' + esc(executionDetail) + "</span></div></div>";
    return resultNotice + '<div class="restore-result-boundary"><strong>Plan retained; nothing executed yet</strong><span>A Restore run starts only after exact-drive, first-tape, isolated-destination, and attended confirmation. Every later tape requires its own exact attended handoff.</span></div><dl class="restore-result-facts">' + facts.map(([name, value]) => "<dt>" + esc(name) + '</dt><dd class="mono">' + esc(value) + "</dd>").join("") + '</dl><div class="restore-result-grid">' + renderPlanRequirements("Restore scope", selection.paths, selectedScope ? "The server did not return normalized selected paths." : "Complete recovery point: every retained entry is included.") + renderPlanRequirements("Required media in order", tapes.map((tape, index) => (index + 1) + ". " + tape), "No media requirement was returned.") + renderPlanRequirements("Dependency chain", dependencies, "No earlier recovery point is required.") + renderPlanRequirements("Required keys", keys, "No recovery key requirement was returned.") + renderPlanRequirements("Verification gates", verification, "No verification prerequisite was returned.") + renderPlanRequirements("Destination", destination, "No destination assessment was returned.") + renderPlanRequirements("Read & staging estimate", estimates, "No work estimate was returned.") + renderPlanRequirements("Blockers", blockers.map(planIssueText), "No blocking prerequisite remains.") + renderPlanRequirements("Warnings", warnings.map(planIssueText), "No planning warning was returned.") + "</div>" + executionAction;
  }

  async function submitRestorePlan(form) {
    const id = form.dataset.recoveryPointId;
    const point = state.data.recoveryPoints.find((item) => recordId(item) === id);
    if (!point) return;
    const values = new FormData(form);
    const destination = String(values.get("destination") || "").trim();
    const errorBox = form.querySelector("#restore-plan-error");
    const submit = form.querySelector('[type="submit"]');
    if (!destination || destination.startsWith("/") || destination.split(/[\\/]+/).includes("..") || /[\u0000-\u001f]/.test(destination)) {
      errorBox.textContent = "Destination must be a contained relative path without parent traversal.";
      errorBox.hidden = false;
      return;
    }
    const current = recoveryPointPlanDraft(point);
    const selection = current.selection && current.selection.kind === "selected_paths"
      ? { kind: "selected_paths", paths: Array.isArray(current.selection.paths) ? current.selection.paths.slice() : [] }
      : { kind: "complete_point", paths: [] };
    if (selection.kind === "selected_paths" && !selection.paths.length) {
      errorBox.textContent = "Select at least one retained file or folder, or plan a complete restore instead.";
      errorBox.hidden = false;
      return;
    }
    const payload = {
      recovery_point_id: id,
      mode: String(values.get("mode") || "file_archive"),
      selection,
      destination,
      conflict_policy: String(values.get("conflict_policy") || "skip"),
      key_available: values.get("key_available") === "on" || !pick(point, "key_lineage_id"),
      key_recovery_package_tested: values.get("key_recovery_package_tested") === "on" || !pick(point, "key_lineage_id"),
      destination_approved: values.get("destination_approved") === "on",
      is_new_destination: values.get("is_new_destination") === "on",
      conflicts_found: current.conflicts_found || 0,
      acl_semantics_supported: values.get("acl_semantics_supported") === "on",
      identity_mapping_complete: values.get("identity_mapping_complete") === "on",
      estimated_required_bytes: current.estimated_required_bytes,
      available_bytes: optionalFormNumber(values, "available_bytes"),
      required_free_reserve_bytes: optionalFormNumber(values, "required_free_reserve_bytes") || 0,
      administrator_reauthenticated: false,
      destructive_preview_accepted: false,
      automatic_publication_requested: false
    };
    state.restorePlanDrafts[id] = payload;
    submit.disabled = true;
    submit.textContent = "Evaluating prerequisites…";
    errorBox.hidden = true;
    try {
      const response = await request("/restores/plan", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(payload)
      });
      const plan = response && response.plan && typeof response.plan === "object" ? response.plan : response;
      if (plan && pick(plan, "id", "plan_id")) state.restorePlans[String(pick(plan, "id", "plan_id"))] = plan;
      openModal("Restore readiness plan", renderRestorePlanResult(plan || {}, point), '<button class="button button-quiet" type="button" data-action="revise-restore-plan" data-id="' + esc(id) + '">Revise assessment</button><button class="button button-primary" type="button" data-action="close-modal">Done</button>');
      const modal = modalLayer.querySelector(".modal");
      if (modal) modal.classList.add("restore-plan-modal", "restore-plan-result-modal");
      live.textContent = plan && plan.ready ? "Restore readiness plan has no blockers. No restore was executed." : "Restore readiness plan retained with blocking prerequisites. No restore was executed.";
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Generate readiness plan";
    }
  }

  function openRestoreRehearsal(planId) {
    const plan = state.restorePlans[String(planId)];
    if (!plan || plan.ready !== true || pick(plan, "execution_supported") !== true) {
      toast("Restore run is not available", "Generate a fresh ready plan for a supported verified Full recovery point with an attended execution contract.");
      return;
    }
    const drives = restorePlanDrives(plan);
    const tapes = restorePlanTapes(plan);
    const selection = restorePlanSelection(plan);
    const selectedScope = selection.kind === "selected_paths";
    if (selectedScope && tapes.length > 1) {
      toast("Selected restore is not available", "Selected-path execution currently requires a single-volume recovery point. Generate a complete-point plan for this multi-tape backup.");
      return;
    }
    if (!restorePlanVolumeContractReady(plan)) {
      toast("Restore run is not available", tapes.length > 1 ? "The server did not explicitly offer multi-volume execution with a matching ordered volume count." : "The server did not return one exact retained cartridge for this execution.");
      return;
    }
    const multiVolume = tapes.length > 1;
    const firstTape = tapes[0];
    const destination = objectValue(plan, "destination");
    const destinationPath = pick(destination, "path", "destination") || pick(restorePlanExecution(plan), "destination_subpath", "destination") || pick(plan, "destination_subpath") || "the recorded isolated destination";
    const phrase = restorePlanConfirmation(plan);
    const driveOptions = drives.map((drive) => {
      const driveId = typeof drive === "string" ? drive : recordId(drive);
      const name = typeof drive === "string" ? drive : [pick(drive, "vendor"), pick(drive, "model"), pick(drive, "stable_id")].filter(Boolean).join(" ");
      const path = typeof drive === "string" ? null : pick(drive, "observed_path", "path");
      return '<option value="' + esc(driveId) + '">' + esc(name || driveId) + (path ? " · " + esc(path) : "") + "</option>";
    });
    const onlyDrive = drives.length === 1 ? drives[0] : null;
    const onlyDriveId = onlyDrive ? (typeof onlyDrive === "string" ? onlyDrive : recordId(onlyDrive)) : "";
    const onlyDriveName = onlyDrive ? (typeof onlyDrive === "string" ? onlyDrive : [pick(onlyDrive, "vendor"), pick(onlyDrive, "model"), pick(onlyDrive, "stable_id")].filter(Boolean).join(" ")) : "";
    const onlyDrivePath = onlyDrive && typeof onlyDrive !== "string" ? pick(onlyDrive, "observed_path", "path") : "";
    const restoreDriveField = onlyDrive
      ? '<div class="form-field full"><label>Restore tape drive</label><div class="static-field"><strong>' + esc(onlyDriveName || onlyDriveId) + '</strong><small>' + esc(label(onlyDrivePath || onlyDriveId)) + '</small></div><select id="restore-rehearsal-drive" name="drive_id" required hidden><option value="' + esc(onlyDriveId) + '" selected>' + esc(onlyDriveName || onlyDriveId) + '</option></select></div>'
      : '<div class="form-field full"><label for="restore-rehearsal-drive">Restore tape drive</label><select class="select" id="restore-rehearsal-drive" name="drive_id" required>' + driveOptions.join("") + '</select></div>';
    const boundary = multiVolume
      ? "This Alpha restores " + (selectedScope ? "the planned selected scope" : "the complete recovery point") + " across " + tapes.length + " exact ordered cartridges. Load only tape 1 now; the run pauses durably and names each next tape before it can continue."
      : "This Alpha restores " + (selectedScope ? "the planned selected scope" : "the complete recovery point") + " from one retained cartridge.";
    const body = '<form id="restore-rehearsal-form" data-plan-id="' + esc(planId) + '"><input type="hidden" name="preview_hash" value="' + esc(pick(plan, "preview_hash")) + '"><div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Attended ' + (multiVolume ? "multi-tape" : "single-tape") + ' Restore run</strong><span>' + esc(boundary) + ' It writes only beneath the new isolated destination and never writes to tape or source data. File or directory selection, encrypted recovery points, and clean-catalog recovery are not supported. This local console has no application sign-in, so use it only on a trusted management network and keep the operator present.</span></div></div><div class="restore-rehearsal-summary"><div><small>Ordered restore tapes</small><strong>' + esc(tapes.join(" → ")) + '</strong></div><div><small>Load first</small><strong>' + esc(firstTape) + '</strong></div><div><small>Isolated destination</small><strong class="mono">' + esc(destinationPath) + '</strong></div><div><small>Plan preview</small><code>' + esc(pick(plan, "preview_hash")) + '</code></div></div>' + renderRestorePlanTapeSequence(tapes, 1) + '<div class="form-grid">' + restoreDriveField + '<div class="form-field full"><small>Load tape 1. TapeScale reads its internal ID and blocks a mismatch before the restore reads data; you do not need to type or attest the tape label.</small></div><div class="form-field full"><label class="check-option danger-check"><input type="checkbox" name="isolated_destination_confirmed" required> Restore into <strong class="mono">' + esc(destinationPath) + '</strong>, the new isolated destination shown above.</label></div><div class="form-field full"><label for="restore-rehearsal-actor">Operator</label><input class="input" id="restore-rehearsal-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="restore-rehearsal-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit"' + (drives.length ? "" : " disabled") + '>Verify tape ID and start restore</button></div></form>';
    const scopeSummary = '<div><small>Restore scope</small><strong>' + (selectedScope ? esc(selection.paths.length) + " selected path" + (selection.paths.length === 1 ? "" : "s") : "Complete recovery point") + "</strong></div>";
    const scopedBody = body
      .replace('<div><small>Plan preview</small>', scopeSummary + '<div><small>Plan preview</small>')
      .replace("File or directory selection, encrypted recovery points, and clean-catalog recovery are not supported.", selectedScope ? "This run is immutably bound to the normalized paths and selection hash in the server-issued plan; encrypted recovery points and clean-catalog recovery are not supported." : "This run is immutably bound to the complete-point scope in the server-issued plan; encrypted recovery points and clean-catalog recovery are not supported.");
    openModal("Start Restore run", scopedBody);
    const input = document.querySelector("#restore-rehearsal-actor");
    if (input) input.focus();
  }

  async function submitRestoreRehearsal(form) {
    const values = new FormData(form);
    const planId = form.dataset.planId;
    const plan = state.restorePlans[String(planId)];
    const multiVolume = restorePlanMultiVolumeSupported(plan || {});
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#restore-rehearsal-error");
    const phrase = restorePlanConfirmation(plan || { id: planId });
    if (values.get("isolated_destination_confirmed") !== "on") {
      errorBox.textContent = "Confirm the isolated restore destination before starting.";
      errorBox.hidden = false;
      return;
    }
    submit.disabled = true;
    submit.textContent = "Starting Restore run…";
    errorBox.hidden = true;
    try {
      const response = await request(endpoints.restoreRehearsals, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          plan_id: planId,
          preview_hash: String(values.get("preview_hash") || ""),
          drive_id: String(values.get("drive_id") || ""),
          confirmation: phrase,
          tape_loaded_confirmed: true,
          isolated_destination_confirmed: true,
          attended_confirmed: true,
          actor: String(values.get("actor") || "").trim()
        })
      });
      const rehearsal = response && (response.rehearsal || response.run || response);
      if (rehearsal && typeof rehearsal === "object") {
        state.data.restoreRehearsals = [rehearsal].concat(state.data.restoreRehearsals.filter((item) => recordId(item) !== recordId(rehearsal)));
        state.selectedRestoreRehearsalId = recordId(rehearsal);
      }
      closeModal();
      await loadOne("restoreRehearsals");
      const selected = selectedRestoreRehearsal();
      if (selected) await loadRestoreRehearsalDetail(recordId(selected), true);
      updateChrome();
      render();
      scheduleRestoreRehearsalPoll();
      live.textContent = "Restore run queued. The Recovery Vault is showing its durable phase timeline.";
      toast("Restore run queued", multiVolume ? "Keep tape 1 loaded. TapeScale will pause and identify each exact next cartridge in the Recovery Vault." : "Keep the exact tape loaded and the isolated destination online.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Start Restore run";
    }
  }

  function restoreMediaReadinessValue(payload) {
    if (!payload || typeof payload !== "object") return {};
    const nested = payload.readiness && typeof payload.readiness === "object" ? payload.readiness : {};
    return Object.assign({}, payload, nested);
  }

  async function loadRestoreMediaReadiness(id) {
    const payload = await request(endpoints.restoreRehearsals + "/" + encodeURIComponent(id) + "/media-readiness");
    const readiness = restoreMediaReadinessValue(payload);
    state.data.restoreMediaReadiness[id] = readiness;
    return readiness;
  }

  function restoreReadinessMediaRequest(readiness) {
    return objectValue(readiness, "media_request", "current_media_request");
  }

  function restoreReadinessHandoff(readiness) {
    return objectValue(readiness, "media_handoff", "handoff");
  }

  function restoreReadinessCandidates(readiness) {
    const handoff = restoreReadinessHandoff(readiness);
    let candidates = arrayValue(readiness, "candidates", "eligible_pairs", "compatible_pairs");
    if (!candidates.length) candidates = arrayValue(handoff, "candidates", "eligible_pairs", "compatible_pairs");
    const recommended = pick(readiness, "recommended_candidate", "candidate") || pick(handoff, "recommended_candidate", "candidate");
    if (!candidates.length && recommended && typeof recommended === "object") candidates = [recommended];
    const directDrive = objectValue(readiness, "drive");
    if (Object.keys(directDrive).length) candidates = candidates.map((candidate) => Object.assign({ drive: directDrive }, candidate));
    return candidates;
  }

  function restoreMediaCandidateDrive(candidate) {
    const nested = objectValue(candidate, "drive");
    const driveId = String(pick(candidate, "drive_id") || recordId(nested) || "");
    return state.data.drives.find((drive) => recordId(drive) === driveId) || Object.assign({
      id: driveId,
      stable_id: pick(candidate, "stable_id", "expected_stable_id"),
      observed_path: pick(candidate, "device_path", "observed_path", "path")
    }, nested);
  }

  function restoreMediaBlockerMessage(readiness) {
    const blockers = arrayValue(readiness, "blockers");
    const blocker = blockers[0];
    return blocker ? String(pick(blocker, "message", "detail", "reason") || planIssueText(blocker)) : String(pick(readiness, "reason") || "No currently safe drive can accept this exact restore tape.");
  }

  function restoreMediaModalCurrent(form, token) {
    return token === state.restoreMediaModalToken && !modalLayer.hidden && Boolean(form && form.isConnected);
  }

  async function openRestoreMediaHandoff(id) {
    if (!id) return;
    const token = ++state.restoreMediaModalToken;
    openModal("Load next restore tape", '<div class="source-browser-loading" role="status"><span class="spinner" aria-hidden="true"></span><strong>Rechecking the exact tape request…</strong><small>The Restore run remains durably paused while this page refreshes.</small></div>');
    let readiness;
    try {
      readiness = await loadRestoreMediaReadiness(id);
    } catch (error) {
      if (token !== state.restoreMediaModalToken || modalLayer.hidden) return;
      openModal("Load next restore tape", '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not load the restore media request</strong><span>' + esc(errorMessage(error)) + '</span></div></div><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button button-primary" type="button" data-action="open-restore-media-handoff" data-id="' + esc(id) + '">Try again</button></div>');
      return;
    }
    if (token !== state.restoreMediaModalToken || modalLayer.hidden) return;
    const requestRecord = restoreReadinessMediaRequest(readiness);
    const handoff = restoreReadinessHandoff(readiness);
    const required = pick(handoff, "required") === true;
    const waiting = pick(handoff, "waiting") === true || String(pick(handoff, "state") || "").toLowerCase() === "waiting_for_media";
    if (!required || !waiting) {
      closeModal();
      await Promise.all([loadOne("restoreRehearsals"), loadRestoreRehearsalDetail(id, true)]);
      render();
      toast("Tape request changed", "This Restore run is no longer waiting for that handoff. Current durable status is now displayed.");
      return;
    }
    const requestId = String(pick(requestRecord, "id", "request_id") || "");
    const volumeOrder = Number(pick(handoff, "next_volume_order", "volume_order") || pick(requestRecord, "volume_order", "volume_sequence"));
    const totalVolumes = Number(pick(handoff, "total_volumes", "volume_count") || arrayValue(readiness, "volumes", "required_volumes").length);
    const cartridgeId = String(pick(handoff, "next_cartridge_id", "expected_cartridge_id", "cartridge_id") || pick(requestRecord, "expected_cartridge_id", "cartridge_id") || "");
    const cartridgeLabel = String(pick(handoff, "next_cartridge_label", "next_volume_label", "expected_cartridge_label", "cartridge_label") || pick(requestRecord, "expected_cartridge_label", "cartridge_label", "expected_volume_label") || "");
    const confirmation = String(pick(handoff, "confirmation_phrase", "required_confirmation") || pick(requestRecord, "confirmation_phrase", "required_confirmation") || "");
    if (!requestId || !Number.isInteger(volumeOrder) || volumeOrder < 1 || !cartridgeId || !cartridgeLabel || !confirmation) {
      openModal("Load next restore tape", '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Incomplete durable tape request</strong><span>The server did not bind this handoff to one request ID, ordered volume, cartridge, label, and authorization token. No tape was accepted.</span></div></div><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button button-primary" type="button" data-action="open-restore-media-handoff" data-id="' + esc(id) + '">Check again</button></div>');
      return;
    }
    const candidates = restoreReadinessCandidates(readiness);
    const blockers = arrayValue(readiness, "blockers");
    const drives = candidates.map(restoreMediaCandidateDrive).filter((drive, index, values) => recordId(drive) && values.findIndex((item) => recordId(item) === recordId(drive)) === index);
    const blocked = pick(readiness, "ready") !== true || blockers.length > 0 || drives.length === 0;
    const driveOptions = drives.map((drive) => '<option value="' + esc(recordId(drive)) + '" data-stable-id="' + esc(pick(drive, "stable_id")) + '"' + (drives.length === 1 ? " selected" : "") + '>' + esc([pick(drive, "vendor"), pick(drive, "model", "stable_id"), pick(drive, "observed_path", "path")].filter(Boolean).join(" · ")) + "</option>").join("");
    const selectedDrive = drives.length === 1 ? drives[0] : null;
    const driveField = selectedDrive
      ? '<div class="form-field full"><label>Restore tape drive</label><div class="static-field"><strong>' + esc(label(pick(selectedDrive, "model", "stable_id"))) + '</strong><small>' + esc(label(pick(selectedDrive, "observed_path", "path", "stable_id"))) + '</small></div><select id="restore-media-drive" name="drive_id" required hidden><option value="' + esc(recordId(selectedDrive)) + '" data-stable-id="' + esc(pick(selectedDrive, "stable_id")) + '" selected>' + esc(label(pick(selectedDrive, "model", "stable_id"))) + '</option></select></div>'
      : '<div class="form-field full"><label for="restore-media-drive">Restore tape drive</label><select class="select" id="restore-media-drive" name="drive_id" required><option value="">Choose drive</option>' + driveOptions + '</select></div>';
    const pseudoRun = {
      state: "running",
      phase: "waiting_for_media",
      volumes: arrayValue(readiness, "volumes", "required_volumes"),
      media_request: requestRecord,
      media_handoff: handoff
    };
    const blockedNotice = blocked ? '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Exact tape handoff is not ready</strong><span>' + esc(restoreMediaBlockerMessage(readiness)) + '</span></div><button class="button button-small" type="button" data-action="open-restore-media-handoff" data-id="' + esc(id) + '">Check again</button></div>' : "";
    const body = '<form id="restore-media-handoff-form" data-run-id="' + esc(id) + '" data-request-id="' + esc(requestId) + '" data-volume-order="' + esc(volumeOrder) + '" data-cartridge-id="' + esc(cartridgeId) + '" data-cartridge-label="' + esc(cartridgeLabel) + '" data-confirmation="' + esc(confirmation) + '"><div class="backup-boundary info restore-media-boundary"><span aria-hidden="true">✓</span><div><strong>Load tape ' + esc(volumeOrder) + ' of ' + esc(totalVolumes || "?") + ': ' + esc(cartridgeLabel) + '</strong><p>Unload and remove the previous tape, then insert this cartridge. TapeScale reads the internal tape ID and blocks a mismatch before the restore reads data. Nothing is written to tape.</p></div></div>' + renderRestoreVolumeSequence(pseudoRun) + '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Attended Alpha restore</strong><span>This continues one complete Full-point restore into its existing isolated destination. Selective, encrypted, and clean-catalog recovery remain unsupported. This local console has no application sign-in.</span></div></div>' + blockedNotice + '<div class="form-grid"' + (blocked ? " hidden" : "") + '>' + driveField + '<div class="form-field full"><label>Required archive tape</label><div class="restore-exact-media"><strong>' + esc(cartridgeLabel) + '</strong><span>Tape ' + esc(volumeOrder) + ' of ' + esc(totalVolumes || "?") + ' · ID verified before read</span></div></div><div class="form-field full"><small>The button below continues this read-only handoff. TapeScale refreshes the durable request and drive identity, then reads the loaded tape ID itself; no typed phrase or repeated tape attestation is needed.</small></div></div><p class="notice danger" id="restore-media-error" role="alert" aria-live="assertive" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button button-primary" type="submit"' + (blocked ? " disabled" : "") + '>Verify tape ID and continue</button></div></form>';
    openModal("Load restore tape " + volumeOrder, body);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("restore-media-modal");
  }

  async function submitRestoreMediaHandoff(form) {
    const runId = form.dataset.runId;
    const token = state.restoreMediaModalToken;
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#restore-media-error");
    submit.disabled = true;
    submit.textContent = "Rechecking exact tape request…";
    errorBox.hidden = true;
    try {
      const driveId = String(values.get("drive_id") || "");
      const readiness = await loadRestoreMediaReadiness(runId);
      if (!restoreMediaModalCurrent(form, token)) return;
      const requestRecord = restoreReadinessMediaRequest(readiness);
      const handoff = restoreReadinessHandoff(readiness);
      const currentRequestId = String(pick(requestRecord, "id", "request_id") || "");
      const currentOrder = Number(pick(handoff, "next_volume_order", "volume_order") || pick(requestRecord, "volume_order", "volume_sequence"));
      const currentCartridgeId = String(pick(handoff, "next_cartridge_id", "expected_cartridge_id", "cartridge_id") || pick(requestRecord, "expected_cartridge_id", "cartridge_id") || "");
      const currentLabel = String(pick(handoff, "next_cartridge_label", "next_volume_label", "expected_cartridge_label", "cartridge_label") || pick(requestRecord, "expected_cartridge_label", "cartridge_label", "expected_volume_label") || "");
      const currentConfirmation = String(pick(handoff, "confirmation_phrase", "required_confirmation") || pick(requestRecord, "confirmation_phrase", "required_confirmation") || "");
      if (currentRequestId !== form.dataset.requestId || currentOrder !== Number(form.dataset.volumeOrder) || currentCartridgeId !== form.dataset.cartridgeId || currentLabel !== form.dataset.cartridgeLabel || currentConfirmation !== form.dataset.confirmation) {
        throw new Error("The exact restore tape request changed while this form was open. Review the current durable handoff before continuing.");
      }
      const candidate = restoreReadinessCandidates(readiness).find((item) => recordId(restoreMediaCandidateDrive(item)) === driveId);
      if (!candidate) throw new Error(restoreMediaBlockerMessage(readiness));
      if (String(pick(candidate, "cartridge_id") || "") !== currentCartridgeId || Number(pick(candidate, "volume_order")) !== currentOrder) throw new Error("The currently observed tape does not match the exact requested restore volume.");
      const drive = restoreMediaCandidateDrive(candidate);
      const stableId = String(pick(candidate, "stable_id", "expected_stable_id") || pick(drive, "stable_id") || "");
      if (!stableId) throw new Error("The selected drive has no stable identity in the current readiness response.");
      submit.textContent = "Continuing Restore run…";
      await request(endpoints.restoreRehearsals + "/" + encodeURIComponent(runId) + "/media", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          request_id: currentRequestId,
          drive_id: driveId,
          expected_stable_id: stableId,
          cartridge_id: currentCartridgeId,
          typed_cartridge_label: currentLabel,
          volume_order: currentOrder,
          loaded_media_confirmed: true,
          attended_confirmed: true,
          confirmation: currentConfirmation
        })
      });
      await Promise.all([loadOne("restoreRehearsals"), loadOne("drives"), loadOne("media")]);
      await loadRestoreRehearsalDetail(runId, true);
      if (restoreMediaModalCurrent(form, token)) closeModal();
      updateChrome();
      render();
      scheduleRestoreRehearsalPoll();
      toast("Restore tape accepted", "TapeScale will read the internal tape ID again before continuing the same restore job.");
    } catch (error) {
      if (!restoreMediaModalCurrent(form, token)) return;
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Verify tape ID and continue";
    }
  }

  function openCancelRestoreRehearsal(id) {
    const phrase = "CANCEL RESTORE REHEARSAL " + id;
    const body = '<form id="cancel-restore-rehearsal-form" data-rehearsal-id="' + esc(id) + '"><div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Cancellation is a request, not an immediate tape interruption</strong><span>The worker will stop at a safe engine boundary and retain every event and artifact already produced.</span></div></div><div class="form-field"><label for="cancel-restore-rehearsal-confirmation">Type the exact confirmation</label><input class="input input-mono" id="cancel-restore-rehearsal-confirmation" name="confirmation" autocomplete="off" spellcheck="false" required><small>Required: <strong class="mono">' + esc(phrase) + '</strong></small></div><div class="form-field section"><label for="cancel-restore-rehearsal-actor">Operator</label><input class="input" id="cancel-restore-rehearsal-actor" name="actor" maxlength="128" value="Web operator" required></div><p class="notice danger" id="cancel-restore-rehearsal-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Keep running</button><button class="button button-danger" type="submit">Request safe cancel</button></div></form>';
    openModal("Cancel Restore run", body);
    document.querySelector("#cancel-restore-rehearsal-confirmation").focus();
  }

  async function submitCancelRestoreRehearsal(form) {
    const id = form.dataset.rehearsalId;
    const values = new FormData(form);
    const errorBox = form.querySelector("#cancel-restore-rehearsal-error");
    const submit = form.querySelector('[type="submit"]');
    const phrase = "CANCEL RESTORE REHEARSAL " + id;
    if (String(values.get("confirmation") || "") !== phrase) {
      errorBox.textContent = "Confirmation must exactly match the displayed phrase.";
      errorBox.hidden = false;
      return;
    }
    submit.disabled = true;
    submit.textContent = "Recording request…";
    errorBox.hidden = true;
    try {
      await request(endpoints.restoreRehearsals + "/" + encodeURIComponent(id) + "/cancel", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ confirmation: phrase, actor: String(values.get("actor") || "").trim() })
      });
      closeModal();
      await Promise.all([loadOne("restoreRehearsals"), loadRestoreRehearsalDetail(id, true)]);
      updateChrome();
      render();
      scheduleRestoreRehearsalPoll();
      toast("Safe cancellation requested", "The worker will retain evidence and stop at an allowed boundary.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Request safe cancel";
    }
  }

  async function downloadRestoreRehearsalEvidence(button) {
    const id = button.dataset.id;
    if (!id) return;
    const original = button.textContent;
    button.disabled = true;
    button.textContent = "Preparing evidence…";
    try {
      const response = await fetch(API + endpoints.restoreRehearsals + "/" + encodeURIComponent(id) + "/evidence", { headers: { Accept: "application/json" }, cache: "no-store" });
      const body = await response.text();
      if (!response.ok) {
        let payload = null;
        try { payload = JSON.parse(body); } catch (_) { payload = null; }
        const error = new Error("Request failed with HTTP " + response.status);
        error.payload = payload || { message: body };
        throw error;
      }
      let content = body;
      try { content = JSON.stringify(JSON.parse(body), null, 2) + "\n"; } catch (_) { /* Preserve server bytes if JSON formatting is unavailable. */ }
      const disposition = response.headers.get("Content-Disposition") || "";
      const match = disposition.match(/filename\*?=(?:UTF-8''|\")?([^\";]+)/i);
      const suggested = match ? decodeURIComponent(match[1].replace(/^\"|\"$/g, "")) : "tapescale-restore-run-" + id + "-evidence.json";
      const filename = suggested.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+/, "") || "tapescale-restore-run-evidence.json";
      const url = URL.createObjectURL(new Blob([content], { type: "application/json;charset=utf-8" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = filename;
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast("Restore evidence downloaded", "Saved the bounded canonical report as " + filename + ".");
    } catch (error) {
      toast("Evidence download failed", errorMessage(error));
    } finally {
      button.disabled = false;
      button.textContent = original;
    }
  }

  async function downloadRecoveryEvidence(button) {
    const id = button.dataset.id;
    if (!id) return;
    const original = button.textContent;
    button.disabled = true;
    button.textContent = "Preparing evidence…";
    try {
      const response = await fetch(API + endpoints.recoveryPoints + "/" + encodeURIComponent(id) + "/evidence", {
        headers: { Accept: "application/json" },
        cache: "no-store"
      });
      const textBody = await response.text();
      if (!response.ok) {
        let payload = null;
        try { payload = JSON.parse(textBody); } catch (_) { payload = null; }
        const error = new Error("Request failed with HTTP " + response.status);
        error.payload = payload || { message: textBody };
        throw error;
      }
      let content = textBody;
      try { content = JSON.stringify(JSON.parse(textBody), null, 2) + "\n"; } catch (_) { /* Preserve a valid server-provided JSON stream as received. */ }
      const disposition = response.headers.get("Content-Disposition") || "";
      const match = disposition.match(/filename\*?=(?:UTF-8''|\")?([^\";]+)/i);
      const suggested = match ? decodeURIComponent(match[1].replace(/^\"|\"$/g, "")) : "tapescale-recovery-evidence-" + id + ".json";
      const filename = suggested.replace(/[^A-Za-z0-9._-]+/g, "-").replace(/^-+/, "") || "tapescale-recovery-evidence.json";
      const url = URL.createObjectURL(new Blob([content], { type: "application/json;charset=utf-8" }));
      const link = document.createElement("a");
      link.href = url;
      link.download = filename;
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast("Evidence downloaded", "The canonical recovery report was saved as " + filename + ".");
    } catch (error) {
      toast("Evidence download failed", errorMessage(error));
    } finally {
      button.disabled = false;
      button.textContent = original;
    }
  }

  function operationKey(prefix) {
    const suffix = window.crypto && typeof window.crypto.randomUUID === "function" ? window.crypto.randomUUID() : Date.now() + "-" + Math.random().toString(16).slice(2);
    return prefix + "-" + suffix;
  }

  function openLocationForm() {
    const body = '<form id="location-form"><div class="notice info"><span class="notice-icon" aria-hidden="true">◇</span><div class="notice-copy"><strong>Define a physical custody location</strong><span>Creating a location does not move any cartridge. Custody changes only after a physical confirmation.</span></div></div><div class="form-grid"><div class="form-field full"><label for="location-name">Location name</label><input class="input" id="location-name" name="name" maxlength="256" required placeholder="Iron Mountain · Vault B"></div><div class="form-field"><label for="location-kind">Location type</label><select class="select" id="location-kind" name="kind"><option value="onsite">On-site</option><option value="offsite">Off-site</option><option value="in_transit">In transit</option><option value="device">Tape device</option><option value="unknown">Unknown</option></select></div><div class="form-field"><label for="location-contact">Contact or carrier</label><input class="input" id="location-contact" name="contact" maxlength="256" placeholder="Optional"></div><div class="form-field full"><label for="location-address">Address / handling detail</label><textarea class="textarea" id="location-address" name="address" maxlength="2000" placeholder="Optional physical address, vault reference, or handling instructions"></textarea></div><div class="form-field full"><label for="location-actor">Operator label</label><input class="input" id="location-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="location-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Create location</button></div></form>';
    openModal("Add custody location", body);
    document.querySelector("#location-name").focus();
  }

  async function submitLocation(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#location-error");
    submit.disabled = true;
    submit.textContent = "Creating…";
    errorBox.hidden = true;
    try {
      await request(endpoints.locations, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          name: String(values.get("name") || "").trim(),
          kind: String(values.get("kind") || "onsite"),
          details: {
            contact: String(values.get("contact") || "").trim() || null,
            address: String(values.get("address") || "").trim() || null
          },
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await loadOne("locations");
      render();
      toast("Location created", "The location is available for movement planning; no cartridge custody changed.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Create location";
    }
  }

  function localDateTimeValue(value) {
    const input = value instanceof Date ? value : new Date(value);
    const adjusted = new Date(input.getTime() - input.getTimezoneOffset() * 60000);
    return adjusted.toISOString().slice(0, 16);
  }

  function mediaMatchesMovementSource(item, sourceValue) {
    const nestedLocation = objectValue(item, "confirmed_location", "location");
    const rawLocationId = pick(item, "confirmed_location_id", "location_id") || pick(nestedLocation, "id", "uuid");
    const rawLocationName = pick(item, "confirmed_location_name", "location_name") || pick(nestedLocation, "name");
    if (sourceValue === "unknown") return !rawLocationId && !rawLocationName;
    const locationRecord = state.data.locations.find((locationItem) => recordId(locationItem) === sourceValue);
    if (!locationRecord) return false;
    const resolvedLocationId = mediaLocationId(item);
    return resolvedLocationId !== "unknown"
      ? resolvedLocationId === sourceValue
      : String(rawLocationName || "") === String(pick(locationRecord, "name") || "");
  }

  function movementMediaChoices(sourceValue) {
    const candidates = state.data.media.filter((item) => mediaMatchesMovementSource(item, sourceValue));
    if (!candidates.length) return '<div class="vault-section-empty compact">' + (sourceValue === "unknown" ? "No unlocated cartridge is available for onboarding." : "No cartridge is confirmed at this source location.") + "</div>";
    return candidates.map((item) => {
      const reserved = Boolean(pick(item, "reserved_by"));
      const blockers = reserved ? "Reserved by " + pick(item, "reserved_by") : count(pick(item, "active_holds")) ? pick(item, "active_holds") + " active hold(s); movement planning may be blocked" : "Available for exact-set planning";
      return '<label class="movement-media-choice' + (reserved ? " blocked" : "") + '"><input type="checkbox" name="cartridge_ids" value="' + esc(recordId(item)) + '"' + (reserved ? " disabled" : "") + '><span class="custody-tape-glyph" aria-hidden="true">▦</span><span><strong>' + esc(mediaName(item)) + '</strong><small>' + esc(pick(item, "barcode") ? "Barcode " + pick(item, "barcode") + " · " + blockers : blockers) + "</small></span></label>";
    }).join("");
  }

  function updateMovementMediaChoices(form) {
    const source = String(new FormData(form).get("source_location_id") || "unknown");
    const container = form.querySelector("#movement-media-choices");
    if (container) container.innerHTML = movementMediaChoices(source);
    const onboarding = form.querySelector("#unknown-onboarding-notice");
    if (onboarding) onboarding.hidden = source !== "unknown";
  }

  function openMovementForm() {
    if (!state.data.locations.length || !state.data.media.length) return;
    const endpointLocations = state.data.locations.filter((item) => ["onsite", "offsite", "device"].includes(locationKind(item)));
    if (!endpointLocations.length) return;
    const unlocated = state.data.media.some((item) => mediaMatchesMovementSource(item, "unknown") && !pick(item, "reserved_by"));
    const initialSource = unlocated ? "unknown" : recordId(endpointLocations[0]);
    const locationOptions = endpointLocations.map((item) => '<option value="' + esc(recordId(item)) + '"' + (recordId(item) === initialSource ? " selected" : "") + '>' + esc(label(pick(item, "name"))) + " · " + esc(human(locationKind(item))) + "</option>");
    const destinationOptions = endpointLocations.map((item) => '<option value="' + esc(recordId(item)) + '">' + esc(label(pick(item, "name"))) + " · " + esc(human(locationKind(item))) + "</option>");
    const transitOptions = ['<option value="">No declared transit location</option>'].concat(state.data.locations.filter((item) => locationKind(item) === "in_transit").map((item) => '<option value="' + esc(recordId(item)) + '">' + esc(label(pick(item, "name"))) + "</option>"));
    const due = localDateTimeValue(new Date(Date.now() + 24 * 60 * 60 * 1000));
    const body = '<form id="movement-form" data-idempotency-key="' + esc(operationKey("movement")) + '"><div class="custody-plan-banner"><strong>Plan intent—not custody proof</strong><span>The selected cartridges will be reserved. Their confirmed locations remain unchanged until a physical handoff is appended.</span></div><div class="form-grid"><div class="form-field"><label for="movement-kind">Movement type</label><select class="select" id="movement-kind" name="kind"><option value="take_offsite">Take off-site</option><option value="return">Return on-site</option><option value="swap">Swap media</option><option value="recall">Emergency recall</option></select></div><div class="form-field"><label for="movement-external-id">Operator reference</label><input class="input" id="movement-external-id" name="external_id" maxlength="128" placeholder="Optional · NOV-2026-VAULT"></div><div class="form-field"><label for="movement-source">Confirmed source</label><select class="select" id="movement-source" name="source_location_id"><option value="unknown"' + (initialSource === "unknown" ? " selected" : "") + '>Unknown / unlocated onboarding</option>' + locationOptions.join("") + '</select></div><div class="form-field"><label for="movement-destination">Planned destination</label><select class="select" id="movement-destination" name="destination_location_id" required><option value="">Select destination</option>' + destinationOptions.join("") + '</select></div><div class="form-field"><label for="movement-transit">Transit location</label><select class="select" id="movement-transit" name="transit_location_id">' + transitOptions.join("") + '</select></div><div class="form-field"><label for="movement-due">Due</label><input class="input" id="movement-due" name="due_at" type="datetime-local" value="' + esc(due) + '" required></div><div class="form-field full"><label for="movement-reason">Reason and handling objective</label><textarea class="textarea" id="movement-reason" name="reason" maxlength="2000" required placeholder="Deliver the newest complete verified recovery point to off-site custody."></textarea></div><div class="form-field full"><div class="notice warning" id="unknown-onboarding-notice"' + (initialSource === "unknown" ? "" : " hidden") + '><span class="notice-icon" aria-hidden="true">?</span><div class="notice-copy"><strong>Unknown-location onboarding</strong><span>Only direct physical confirmation can advance unlocated media. Departure cannot be claimed without a confirmed source.</span></div></div><fieldset class="movement-media-fieldset"><legend>Exact cartridge set</legend><div id="movement-media-choices">' + movementMediaChoices(initialSource) + '</div></fieldset></div><div class="form-field full"><label for="movement-actor">Operator label</label><input class="input" id="movement-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="movement-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Reserve tapes and create plan</button></div></form>';
    openModal("Plan custody movement", body);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("custody-modal");
    document.querySelector("#movement-kind").focus();
  }

  async function submitMovement(form) {
    const values = new FormData(form);
    const cartridgeIds = values.getAll("cartridge_ids").map(String);
    const errorBox = form.querySelector("#movement-error");
    const submit = form.querySelector('[type="submit"]');
    if (!cartridgeIds.length) {
      errorBox.textContent = "Select at least one exact cartridge.";
      errorBox.hidden = false;
      return;
    }
    const source = String(values.get("source_location_id") || "unknown");
    const due = new Date(String(values.get("due_at") || ""));
    if (Number.isNaN(due.getTime())) {
      errorBox.textContent = "Enter a valid due date and time.";
      errorBox.hidden = false;
      return;
    }
    const payload = {
      idempotency_key: form.dataset.idempotencyKey,
      kind: String(values.get("kind")),
      source_location_id: source === "unknown" ? null : source,
      destination_location_id: String(values.get("destination_location_id")),
      transit_location_id: String(values.get("transit_location_id") || "") || null,
      cartridge_ids: cartridgeIds,
      reason: String(values.get("reason") || "").trim(),
      due_at: due.toISOString(),
      actor: String(values.get("actor") || "").trim() || null
    };
    const externalId = String(values.get("external_id") || "").trim();
    if (externalId) payload.external_id = externalId;
    submit.disabled = true;
    submit.textContent = "Reserving exact tapes…";
    errorBox.hidden = true;
    try {
      const response = await request(endpoints.movements, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(payload)
      });
      closeModal();
      await Promise.all([loadOne("movements"), loadOne("media")]);
      const createdId = String(
        pick(response && response.receipt, "movement_task_id", "id")
        || pick(response && response.movement && response.movement.summary, "id", "movement_task_id")
        || pick(response, "movement_task_id", "id")
        || ""
      );
      const created = state.data.movements.find((item) => recordId(item) === createdId || (externalId && String(pick(item, "external_id")) === externalId)) || state.data.movements[0];
      if (created) await selectMovement(recordId(created));
      else render();
      toast("Movement planned", "The exact cartridges are reserved. Confirmed physical locations have not changed.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Reserve tapes and create plan";
    }
  }

  function selectedCustodyCartridges(action) {
    const allowed = action === "arrival" ? "departed" : "planned";
    return Array.from(document.querySelectorAll('[name="movement_cartridge"]:checked')).filter((input) => input.dataset.stage === allowed);
  }

  function updateCustodyActionButtons() {
    const checkedInputs = Array.from(document.querySelectorAll('[name="movement_cartridge"]:checked'));
    document.querySelectorAll('[data-action="confirm-custody"]').forEach((button) => {
      const allowed = button.dataset.confirmAction === "arrival" ? "departed" : "planned";
      button.disabled = !checkedInputs.length || !checkedInputs.every((input) => input.dataset.stage === allowed);
    });
    const selectAll = document.querySelector("#custody-select-all");
    const actionable = Array.from(document.querySelectorAll('[name="movement_cartridge"]:not(:disabled)'));
    if (selectAll) {
      selectAll.checked = actionable.length > 0 && actionable.every((input) => input.checked);
      selectAll.indeterminate = actionable.some((input) => input.checked) && !selectAll.checked;
    }
  }

  function openCustodyConfirmation(button) {
    const action = button.dataset.confirmAction;
    const movementId = button.dataset.id;
    const selected = selectedCustodyCartridges(action);
    const detail = movementDetail(movementId);
    const summary = detail && detail.summary ? detail.summary : state.data.movements.find((item) => recordId(item) === movementId);
    if (!selected.length || !summary) return;
    const hiddenInputs = selected.map((input) => '<input type="hidden" name="cartridge_ids" value="' + esc(input.value) + '">').join("");
    const labels = selected.map((input) => input.dataset.label);
    const actionText = action === "departure" ? "departure into transit" : action === "arrival" ? "arrival at the destination" : "direct handoff to the destination";
    const itemCountText = "This append-only event applies to " + selected.length + " exact cartridge" + (selected.length === 1 ? "" : "s") + ". Unselected cartridges remain unchanged.";
    const body = '<form id="custody-confirm-form" data-movement-id="' + esc(movementId) + '" data-action-name="' + esc(action) + '" data-idempotency-key="' + esc(operationKey("custody-" + action)) + '">' + hiddenInputs + '<input type="hidden" name="expected_confirmation_version" value="' + esc(pick(summary, "confirmation_version")) + '"><div class="custody-confirm-hero"><span aria-hidden="true">✓</span><div><strong>Physically confirm ' + esc(actionText) + '</strong><p>' + esc(itemCountText) + '</p></div></div><div class="custody-confirm-tapes">' + labels.map((item) => "<code>" + esc(item) + "</code>").join("") + '</div><div class="form-grid"><div class="form-field full"><label class="check-option custody-physical-check"><input type="checkbox" name="physically_confirmed" required> I am physically handling or directly witnessing these exact labeled cartridges at this custody boundary.</label></div><div class="form-field full"><label for="custody-confirm-note">Handoff note</label><textarea class="textarea" id="custody-confirm-note" name="note" maxlength="2000" placeholder="Courier reference, receiving person, seal condition, or exception detail"></textarea></div><div class="form-field full"><label for="custody-confirm-actor">Operator label</label><input class="input" id="custody-confirm-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="custody-confirm-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Append physical confirmation</button></div></form>';
    openModal("Confirm physical custody", body);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("custody-modal");
  }

  async function submitCustodyConfirmation(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#custody-confirm-error");
    submit.disabled = true;
    submit.textContent = "Appending custody evidence…";
    errorBox.hidden = true;
    try {
      await request(endpoints.movements + "/" + encodeURIComponent(form.dataset.movementId) + "/confirm", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          action: form.dataset.actionName,
          cartridge_ids: values.getAll("cartridge_ids").map(String),
          expected_confirmation_version: Number(values.get("expected_confirmation_version")),
          idempotency_key: form.dataset.idempotencyKey,
          physically_confirmed: values.get("physically_confirmed") === "on",
          note: String(values.get("note") || "").trim(),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await Promise.all([loadOne("movements"), loadOne("media"), loadMovementDetail(form.dataset.movementId, true)]);
      render();
      toast("Physical custody appended", "Confirmed locations advanced only for the selected cartridges.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Append physical confirmation";
    }
  }

  function openCancelMovement(id) {
    const detail = movementDetail(id);
    const summary = detail && detail.summary ? detail.summary : state.data.movements.find((item) => recordId(item) === id);
    if (!summary) return;
    const body = '<form id="cancel-movement-form" data-movement-id="' + esc(id) + '" data-idempotency-key="' + esc(operationKey("cancel-movement")) + '"><input type="hidden" name="expected_confirmation_version" value="' + esc(pick(summary, "confirmation_version")) + '"><div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Cancel the remaining movement intent</strong><span>Previously confirmed custody events remain durable. Cancellation releases only tapes that have not completed this task.</span></div></div><div class="form-field"><label for="cancel-movement-reason">Cancellation reason</label><textarea class="textarea" id="cancel-movement-reason" name="reason" maxlength="2000" required></textarea></div><div class="form-field section"><label for="cancel-movement-actor">Operator label</label><input class="input" id="cancel-movement-actor" name="actor" value="Web operator" maxlength="128" required></div><p class="notice danger" id="cancel-movement-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Keep task</button><button class="button button-danger" type="submit">Cancel remaining task</button></div></form>';
    openModal("Cancel movement", body);
  }

  async function submitCancelMovement(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#cancel-movement-error");
    submit.disabled = true;
    submit.textContent = "Cancelling…";
    errorBox.hidden = true;
    try {
      await request(endpoints.movements + "/" + encodeURIComponent(form.dataset.movementId) + "/cancel", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          expected_confirmation_version: Number(values.get("expected_confirmation_version")),
          idempotency_key: form.dataset.idempotencyKey,
          reason: String(values.get("reason") || "").trim(),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await Promise.all([loadOne("movements"), loadOne("media"), loadMovementDetail(form.dataset.movementId, true)]);
      render();
      toast("Movement cancelled", "Unfinished reservations were released; prior custody evidence was preserved.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Cancel remaining task";
    }
  }

  function openCustodyCorrection(button) {
    const movement = selectedMovement();
    const id = recordId(movement);
    const detail = movementDetail(id);
    if (!detail) return;
    const media = list(detail, "media").find((item) => String(pick(item, "cartridge_id")) === button.dataset.cartridgeId);
    if (!media) return;
    const options = state.data.locations.filter((item) => locationKind(item) !== "unknown").map((item) => '<option value="' + esc(recordId(item)) + '">' + esc(label(pick(item, "name"))) + " · " + esc(human(locationKind(item))) + "</option>");
    const body = '<form id="custody-correction-form" data-movement-id="' + esc(id) + '" data-idempotency-key="' + esc(operationKey("custody-correction")) + '"><input type="hidden" name="corrects_event_id" value="' + esc(button.dataset.eventId) + '"><input type="hidden" name="cartridge_id" value="' + esc(button.dataset.cartridgeId) + '"><input type="hidden" name="expected_current_location_id" value="' + esc(pick(media, "confirmed_location_id") || "") + '"><input type="hidden" name="expected_confirmation_version" value="' + esc(pick(detail.summary, "confirmation_version")) + '"><div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Append a correction; never rewrite history</strong><span>The original custody event remains visible. Use this only after physically verifying the current cartridge location.</span></div></div><div class="form-grid"><div class="form-field full"><label>Cartridge</label><div class="static-field"><strong>' + esc(label(pick(media, "internal_label"))) + '</strong><small>Currently confirmed: ' + esc(pick(media, "confirmed_location_name") || "Unknown") + '</small></div></div><div class="form-field full"><label for="correction-location">Correct physical location</label><select class="select" id="correction-location" name="confirmed_location_id" required><option value="">Select verified location</option>' + options.join("") + '</select></div><div class="form-field full"><label class="check-option custody-physical-check"><input type="checkbox" name="physically_confirmed" required> I physically verified this exact cartridge at the corrected location.</label></div><div class="form-field full"><label for="correction-note">Correction reason and evidence</label><textarea class="textarea" id="correction-note" name="note" maxlength="2000" required></textarea></div><div class="form-field full"><label for="correction-actor">Operator label</label><input class="input" id="correction-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="custody-correction-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-danger" type="submit">Append correction</button></div></form>';
    openModal("Correct custody evidence", body);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("custody-modal");
  }

  async function submitCustodyCorrection(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#custody-correction-error");
    submit.disabled = true;
    submit.textContent = "Appending correction…";
    errorBox.hidden = true;
    try {
      await request(endpoints.movements + "/" + encodeURIComponent(form.dataset.movementId) + "/corrections", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          corrects_event_id: String(values.get("corrects_event_id")),
          cartridge_id: String(values.get("cartridge_id")),
          expected_current_location_id: String(values.get("expected_current_location_id") || "") || null,
          confirmed_location_id: String(values.get("confirmed_location_id")),
          expected_confirmation_version: Number(values.get("expected_confirmation_version")),
          idempotency_key: form.dataset.idempotencyKey,
          physically_confirmed: values.get("physically_confirmed") === "on",
          note: String(values.get("note") || "").trim(),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await Promise.all([loadOne("movements"), loadOne("media"), loadMovementDetail(form.dataset.movementId, true)]);
      render();
      toast("Custody correction appended", "The original event remains visible beside the corrective evidence.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Append correction";
    }
  }

  function printMovementManifest() {
    document.body.classList.add("printing-custody-manifest");
    window.print();
    window.setTimeout(() => document.body.classList.remove("printing-custody-manifest"), 500);
  }

  function rememberRecoveryProfile(profile) {
    if (!profile || typeof profile !== "object" || !recordId(profile)) return;
    state.data.recoveryProfiles = [profile].concat(state.data.recoveryProfiles.filter((item) => recordId(item) !== recordId(profile)));
    state.received.add("recoveryProfiles");
    delete state.errors.recoveryProfiles;
  }

  function rememberRecoveryExercise(exercise) {
    if (!exercise || typeof exercise !== "object" || !recordId(exercise)) return;
    state.data.recoveryExercises = [exercise].concat(state.data.recoveryExercises.filter((item) => recordId(item) !== recordId(exercise)));
    state.received.add("recoveryExercises");
    delete state.errors.recoveryExercises;
  }

  function openRecoveryProfile() {
    if (!recoveryLabEnabled()) {
      toast("Recovery exercise is disabled", "Enable the file roundtrip on both the API and worker first.");
      return;
    }
    const body = [
      '<form id="recovery-profile-form">',
      '<div class="notice info"><span class="notice-icon" aria-hidden="true">1</span><div class="notice-copy"><strong>Declare the prepared recovery fixture</strong><span>Both paths are contained subpaths of the source and restore roots configured by the TrueNAS Compose file. TapeScale will not accept host-absolute paths here.</span></div></div>',
      '<div class="form-grid">',
      '<div class="form-field full"><label for="recovery-profile-name">Profile name</label><input class="input" id="recovery-profile-name" name="name" maxlength="128" placeholder="Quarterly recovery fixture" required><small>This name appears in the destructive confirmation and retained evidence.</small></div>',
      '<div class="form-field full"><label for="recovery-source-subpath">Immutable source directory</label><div class="source-browser-input"><input class="input input-mono" id="recovery-source-subpath" name="source_subpath" maxlength="512" placeholder="tank/test/.zfs/snapshot/fixture-2026-11" required autocomplete="off"><button class="button button-quiet" type="button" data-action="open-source-browser" data-browser-target="recovery" aria-controls="recovery-source-browser" aria-expanded="false"><span aria-hidden="true">▰</span> Browse</button></div><small>Browse the same contained read-only source mount used by Backup Center, or enter a relative directory manually.</small><div class="source-browser-selected" id="recovery-source-selection" hidden></div></div>',
      '<section class="backup-source-browser" id="recovery-source-browser" aria-label="Recovery fixture source browser" hidden></section>',
      '<div class="form-field full"><label for="recovery-restore-subpath">Isolated restore subpath</label><input class="input input-mono" id="recovery-restore-subpath" name="restore_subpath" maxlength="512" placeholder="exercises" required><small>Relative to the configured restore root; each run receives its own directory.</small></div>',
      '<div class="form-field full"><label class="check-option danger-check"><input type="checkbox" name="immutable_snapshot_confirmed" required> I confirm the source directory is a prepared immutable snapshot or expendable fixture and will not change during this exercise.</label></div>',
      '</div><p class="notice danger" id="recovery-profile-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Save and choose hardware</button></div></form>'
    ].join("");
    sourceBrowserRequest += 1;
    sourceBrowserPath = "";
    sourceBrowserReadOnly = null;
    sourceBrowserSelectable = false;
    sourceBrowserTarget = { inputId: "recovery-source-subpath", panelId: "recovery-source-browser", summaryId: "recovery-source-selection", nameId: "recovery-profile-name" };
    openModal("Set up a recovery exercise", body);
    document.querySelector("#recovery-profile-name").focus();
  }

  async function submitRecoveryProfile(form) {
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#recovery-profile-error");
    const values = new FormData(form);
    submit.disabled = true;
    submit.textContent = "Validating paths…";
    errorBox.hidden = true;
    try {
      const response = await request(endpoints.recoveryProfiles, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          name: String(values.get("name") || "").trim(),
          source_subpath: String(values.get("source_subpath") || "").trim(),
          restore_subpath: String(values.get("restore_subpath") || "").trim(),
          immutable_snapshot_confirmed: values.get("immutable_snapshot_confirmed") === "on"
        })
      });
      const profile = response && (response.profile || response);
      rememberRecoveryProfile(profile);
      closeModal();
      if (location.hash !== "#recovery-lab") location.hash = "#recovery-lab";
      await loadOne("recoveryProfiles");
      updateChrome();
      render();
      toast("Recovery profile ready", "Choose the exact loaded scratch tape to begin the destructive exercise.");
      const readyDrive = eligibleRecoveryDrives()[0];
      if (profile && readyDrive && eligibleRecoveryMedia(readyDrive).length) window.setTimeout(() => openRecoveryRun(recordId(profile)), 0);
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Save and choose hardware";
    }
  }

  function openRecoveryRun(profileId) {
    if (!recoveryLabEnabled()) {
      toast("Recovery exercise is disabled", "Enable the file roundtrip on both the API and worker first.");
      return;
    }
    const profiles = state.data.recoveryProfiles;
    const drives = eligibleRecoveryDrives();
    const media = eligibleRecoveryMedia(drives[0]);
    if (!profiles.length || !drives.length || !media.length || state.data.recoveryExercises.some(recoveryExerciseActive)) {
      toast("Recovery exercise is not ready", "Review the source, drive, and cartridge readiness cards for the exact blocker.");
      return;
    }
    const profileOptions = profiles.map((profile) => '<option value="' + esc(recordId(profile)) + '" data-name="' + esc(recoveryProfileName(profile)) + '"' + (profileId === recordId(profile) ? " selected" : "") + '>' + esc(recoveryProfileName(profile)) + " · " + esc(label(pick(profile, "source_subpath"))) + "</option>");
    const driveOptions = drives.map((drive) => '<option value="' + esc(recordId(drive)) + '" data-stable-id="' + esc(pick(drive, "stable_id")) + '">' + esc(label(pick(drive, "vendor"))) + " " + esc(label(pick(drive, "model"))) + " · " + esc(label(pick(drive, "stable_id"))) + "</option>");
    const mediaOptions = media.map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '">' + esc(mediaName(item)) + (pick(item, "barcode") ? " · barcode " + esc(pick(item, "barcode")) : "") + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>");
    const body = '<form id="recovery-exercise-form"><div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>This erases the selected cartridge</strong><span>The lab path performs one full unencrypted write, reads it back from physical tape, restores all captured content into isolation, and compares manifests. It is not a production backup policy.</span></div></div><div class="form-grid"><div class="form-field full"><label for="recovery-run-profile">Prepared source profile</label><select class="select" id="recovery-run-profile" name="profile_id" required>' + profileOptions.join("") + '</select></div><div class="form-field full"><label for="recovery-run-drive">Exact loaded drive</label><select class="select" id="recovery-run-drive" name="drive_id" required>' + driveOptions.join("") + '</select><small>The worker will re-probe this stable identity immediately before writing.</small></div><div class="form-field full"><label for="recovery-run-cartridge">Loaded scratch cartridge</label><select class="select" id="recovery-run-cartridge" name="cartridge_id" required>' + mediaOptions.join("") + '</select><small>You are asserting that this registered cartridge is physically loaded in the selected standalone drive.</small></div><div class="form-field full"><label class="check-option danger-check"><input type="checkbox" name="scratch_media_confirmed" required> I physically verified that the loaded cartridge is designated scratch media.</label></div><div class="form-field full"><label class="check-option danger-check"><input type="checkbox" name="destructive_overwrite_confirmed" required> I authorize complete destruction of every existing byte on this cartridge.</label></div><div class="form-field full"><label class="check-option danger-check"><input type="checkbox" name="encryption_deviation_confirmed" required> I understand this G0.2 exercise is intentionally unencrypted and must contain only expendable test data.</label></div><div class="form-field full"><label for="recovery-run-confirmation">Type the exact destructive confirmation</label><input class="input input-mono" id="recovery-run-confirmation" name="confirmation" autocomplete="off" spellcheck="false" required><small id="recovery-run-confirmation-help"></small></div></div><p class="notice danger" id="recovery-run-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-danger" type="submit">Erase tape and prove recovery</button></div></form>';
    openModal("Create a recoverable tape", body);
    updateRecoveryRunConfirmation(document.querySelector("#recovery-exercise-form"));
    document.querySelector("#recovery-run-confirmation").focus();
  }

  function updateRecoveryRunMediaOptions(form) {
    if (!form) return;
    const driveSelect = form.querySelector('[name="drive_id"]');
    const cartridgeSelect = form.querySelector('[name="cartridge_id"]');
    const submit = form.querySelector('[type="submit"]');
    if (!driveSelect || !cartridgeSelect) return;
    const drive = state.data.drives.find((item) => recordId(item) === driveSelect.value);
    const priorCartridgeId = cartridgeSelect.value;
    const media = eligibleRecoveryMedia(drive);
    cartridgeSelect.innerHTML = media.map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (recordId(item) === priorCartridgeId ? " selected" : "") + '>' + esc(mediaName(item)) + (pick(item, "barcode") ? " · barcode " + esc(pick(item, "barcode")) : "") + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>").join("");
    cartridgeSelect.disabled = media.length === 0;
    if (submit) submit.disabled = media.length === 0;
    updateRecoveryRunConfirmation(form);
  }

  function updateRecoveryRunConfirmation(form) {
    if (!form) return;
    const profileSelect = form.querySelector('[name="profile_id"]');
    const cartridgeSelect = form.querySelector('[name="cartridge_id"]');
    const profileOption = profileSelect && profileSelect.options[profileSelect.selectedIndex];
    const cartridgeOption = cartridgeSelect && cartridgeSelect.options[cartridgeSelect.selectedIndex];
    const profileName = profileOption && profileOption.dataset.name;
    const cartridgeLabel = cartridgeOption && cartridgeOption.dataset.label;
    const phrase = profileName && cartridgeLabel ? "WRITE " + profileName + " TO " + cartridgeLabel + " AND RESTORE VERIFY" : "Select a profile and cartridge.";
    const help = form.querySelector("#recovery-run-confirmation-help");
    if (help) help.textContent = "Required: " + phrase;
  }

  async function submitRecoveryExercise(form) {
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#recovery-run-error");
    const values = new FormData(form);
    const profileSelect = form.querySelector('[name="profile_id"]');
    const driveSelect = form.querySelector('[name="drive_id"]');
    const cartridgeSelect = form.querySelector('[name="cartridge_id"]');
    const profileOption = profileSelect.options[profileSelect.selectedIndex];
    const driveOption = driveSelect.options[driveSelect.selectedIndex];
    const cartridgeOption = cartridgeSelect.options[cartridgeSelect.selectedIndex];
    const profileName = profileOption && profileOption.dataset.name;
    const stableId = driveOption && driveOption.dataset.stableId;
    const cartridgeLabel = cartridgeOption && cartridgeOption.dataset.label;
    if (!profileName || !stableId || !cartridgeLabel) return;
    submit.disabled = true;
    submit.textContent = "Queueing recovery proof…";
    errorBox.hidden = true;
    try {
      const response = await request(endpoints.recoveryExercises, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          profile_id: String(values.get("profile_id")),
          drive_id: String(values.get("drive_id")),
          stable_id: stableId,
          cartridge_id: String(values.get("cartridge_id")),
          cartridge_label: cartridgeLabel,
          scratch_media_confirmed: values.get("scratch_media_confirmed") === "on",
          destructive_overwrite_confirmed: values.get("destructive_overwrite_confirmed") === "on",
          encryption_deviation_confirmed: values.get("encryption_deviation_confirmed") === "on",
          confirmation: String(values.get("confirmation") || "")
        })
      });
      const exercise = response && (response.exercise || response.run || response);
      rememberRecoveryExercise(exercise);
      state.selectedRecoveryExerciseId = recordId(exercise);
      closeModal();
      if (location.hash !== "#recovery-lab") location.hash = "#recovery-lab";
      updateChrome();
      render();
      scheduleRecoveryExercisePoll();
      live.textContent = "Physical recovery exercise queued for " + profileName + " on cartridge " + cartridgeLabel + ".";
      toast("Recovery exercise queued", "Opening the durable phase timeline. Keep the source, drive, and restore destination online.");
      await Promise.all([loadOne("recoveryExercises"), loadOne("drives"), loadOne("media")]);
      await loadRecoveryExerciseDetail(state.selectedRecoveryExerciseId);
      updateChrome();
      render();
      scheduleRecoveryExercisePoll();
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Erase tape and prove recovery";
    }
  }

  async function loadRecoveryExerciseDetail(id) {
    if (!id) return;
    const errorKey = "recoveryExercise:" + id;
    try {
      const detail = await request(endpoints.recoveryExercises + "/" + encodeURIComponent(id));
      state.data.recoveryExerciseDetails[id] = detail && typeof detail === "object" ? detail : {};
      const detailedExercise = detail && (detail.exercise || detail.run || (recordId(detail) === id ? detail : null));
      if (detailedExercise) rememberRecoveryExercise(detailedExercise);
      delete state.errors[errorKey];
    } catch (error) {
      state.errors[errorKey] = error;
    }
  }

  async function selectRecoveryExercise(id) {
    if (!id) return;
    state.selectedRecoveryExerciseId = id;
    render();
    await loadRecoveryExerciseDetail(id);
    updateChrome();
    render();
    main.focus();
  }

  function scheduleRecoveryExercisePoll() {
    if (state.recoveryExercisePollTimer) window.clearTimeout(state.recoveryExercisePollTimer);
    const active = state.data.recoveryExercises.filter(recoveryExerciseActive);
    if (!active.length) {
      state.recoveryExercisePollTimer = null;
      return;
    }
    state.recoveryExercisePollTimer = window.setTimeout(async () => {
      const previouslyActive = new Set(active.map(recordId));
      await Promise.all([loadOne("recoveryExercises"), loadOne("drives"), loadOne("media"), loadOne("recoveryPoints"), loadOne("verification")]);
      const selected = state.selectedRecoveryExerciseId || (state.data.recoveryExercises.find(recoveryExerciseActive) && recordId(state.data.recoveryExercises.find(recoveryExerciseActive)));
      if (selected) await loadRecoveryExerciseDetail(selected);
      const completed = state.data.recoveryExercises.find((exercise) => previouslyActive.has(recordId(exercise)) && !recoveryExerciseActive(exercise));
      if (completed) toast("Recovery exercise " + recoveryExerciseState(completed), recoveryExerciseDetail(completed) || "Durable result and evidence are ready.");
      updateChrome();
      render();
      scheduleRecoveryExercisePoll();
    }, 4000);
  }

  function scheduleRestoreRehearsalPoll() {
    if (state.restoreRehearsalPollTimer) window.clearTimeout(state.restoreRehearsalPollTimer);
    const active = state.data.restoreRehearsals.filter(restoreRehearsalActive);
    if (!active.length) {
      state.restoreRehearsalPollTimer = null;
      return;
    }
    state.restoreRehearsalPollTimer = window.setTimeout(async () => {
      const previouslyActive = new Set(active.map(recordId));
      await Promise.all([loadOne("restoreRehearsals"), loadOne("recoveryPoints"), loadOne("verification"), loadOne("drives"), loadOne("media")]);
      const selected = selectedRestoreRehearsal();
      if (selected) await loadRestoreRehearsalDetail(recordId(selected), true);
      const completed = state.data.restoreRehearsals.find((run) => previouslyActive.has(recordId(run)) && !restoreRehearsalActive(run));
      if (completed) toast("Restore run " + restoreRehearsalState(completed), "The durable restore result and evidence are ready in the Recovery Vault.");
      updateChrome();
      render();
      scheduleRestoreRehearsalPoll();
    }, 3500);
  }

  function backupReadinessKey(scope, id) {
    return scope + ":" + id;
  }

  async function loadBackupMediaReadiness(scope, id) {
    const endpoint = scope === "run" ? endpoints.backupRuns : endpoints.backupProfiles;
    const payload = await request(endpoint + "/" + encodeURIComponent(id) + "/media-readiness");
    const readiness = payload && payload.readiness && typeof payload.readiness === "object" ? payload.readiness : null;
    if (!readiness || !Array.isArray(readiness.candidates) || !Array.isArray(readiness.blockers)) throw new Error("TapeScale returned an invalid tape-readiness response.");
    state.data.backupMediaReadiness[backupReadinessKey(scope, id)] = readiness;
    return readiness;
  }

  function backupReadinessCandidates(key) {
    const readiness = state.data.backupMediaReadiness[key];
    return readiness && Array.isArray(readiness.candidates) ? readiness.candidates : [];
  }

  function backupCandidateDrive(candidate) {
    return state.data.drives.find((item) => recordId(item) === String(pick(candidate, "drive_id"))) || {
      id: pick(candidate, "drive_id"),
      stable_id: pick(candidate, "stable_id"),
      observed_path: pick(candidate, "device_path")
    };
  }

  function backupCandidateMedia(candidate) {
    return state.data.media.find((item) => recordId(item) === String(pick(candidate, "cartridge_id"))) || {
      id: pick(candidate, "cartridge_id"),
      internal_label: pick(candidate, "cartridge_label"),
      media_generation: pick(candidate, "media_generation"),
      media_format: pick(candidate, "media_format")
    };
  }

  function backupPrimaryReadinessBlocker(readiness) {
    const blockers = readiness && Array.isArray(readiness.blockers) ? readiness.blockers : [];
    const priority = [
      "request_not_waiting_for_media", "profile_wrong_workflow", "profile_disabled",
      "profile_safety_contract_invalid", "snapshot_unavailable",
      "loaded_tape_generation_mismatch", "loaded_tape_preparation_required", "loaded_tape_identity_unknown", "setup_test_required",
      "resource_busy", "no_tape_drive",
      "drive_not_present", "drive_inaccessible", "drive_identity_unconfirmed",
      "drive_identity_ambiguous", "drive_path_changed", "drive_observation_stale",
      "drive_position_uncertain", "tape_not_loaded", "no_media_in_pool", "no_registered_media",
      "media_write_unverified", "media_wrong_pool", "media_protected", "media_worm",
      "media_identity_conflict", "media_reserved", "media_ineligible", "drive_io_busy"
    ];
    return priority.map((code) => blockers.find((item) => pick(item, "code") === code)).find(Boolean) || blockers[0] || null;
  }

  function backupServerReadinessMessage(readiness) {
    const blocker = backupPrimaryReadinessBlocker(readiness);
    return blocker ? String(pick(blocker, "message") || "No safe drive-and-tape pair is ready.") : "No safe drive-and-tape pair is ready.";
  }

  function backupReadinessRemediation(readiness) {
    const blocker = backupPrimaryReadinessBlocker(readiness);
    const code = String(pick(blocker, "code") || "");
    const action = String(pick(blocker, "action") || "");
    const resourceId = String(pick(blocker, "resource_id") || "");
    const relatedResourceId = String(pick(blocker, "related_resource_id") || "");
    if (action === "choose_snapshot" || ["snapshot_unavailable", "profile_safety_contract_invalid"].includes(code)) {
      return { kind: "choose_snapshot", heading: "Choose an available snapshot", label: "Choose another snapshot" };
    }
    if (action === "open_backup" || ["request_not_waiting_for_media", "profile_wrong_workflow", "profile_disabled"].includes(code)) {
      return { kind: "close", heading: "This backup cannot accept a tape", label: "Return to backup" };
    }
    if (["loaded_tape_generation_mismatch", "loaded_tape_preparation_required", "setup_test_required"].includes(code) && action === "load_tape") {
      return { kind: "refresh", heading: "Load the next prepared scratch tape", label: "Check again" };
    }
    if (action === "prepare_tape" || ["no_registered_media", "setup_test_required", "media_write_unverified"].includes(code)) {
      const pair = ["setup_test_required", "loaded_tape_generation_mismatch", "loaded_tape_preparation_required"].includes(code);
      return {
        kind: "prepare",
        heading: "Prepare a scratch tape",
        label: "Prepare loaded tape",
        driveId: pair || code === "loaded_tape_identity_unknown" ? resourceId : "",
        mediaId: pair ? relatedResourceId : code === "media_write_unverified" ? resourceId : ""
      };
    }
    if (["open_media", "choose_other_tape", "reconcile_media"].includes(action) || ["no_media_in_pool", "media_wrong_pool", "media_protected", "media_worm", "media_identity_conflict", "media_ineligible"].includes(code)) {
      return { kind: "media", heading: "Choose an eligible scratch tape", label: "Open tape inventory", href: "#tapes" };
    }
    if (["reconcile_drive", "connect_drive", "check_device_access", "load_tape"].includes(action) || code.startsWith("drive_") || code === "no_tape_drive" || code === "tape_not_loaded") {
      return { kind: "drive", heading: "The tape drive needs attention", label: "Open drive status", href: "#drives" };
    }
    if (action === "wait" || action === "refresh" || ["resource_busy", "media_reserved"].includes(code)) {
      return { kind: "refresh", heading: "Tape resources are busy", label: "Check again" };
    }
    return { kind: "refresh", heading: "No safe drive and tape pair is ready", label: "Check again" };
  }

  function backupReadinessAction(remediation, scope, id) {
    if (remediation.kind === "prepare") return '<button class="button button-primary button-small" type="button" data-action="prepare-backup-tape" data-' + scope + '-id="' + esc(id) + '"' + (remediation.driveId ? ' data-drive-id="' + esc(remediation.driveId) + '"' : "") + (remediation.mediaId ? ' data-media-id="' + esc(remediation.mediaId) + '"' : "") + '>' + esc(remediation.label) + "</button>";
    if (remediation.kind === "choose_snapshot") return '<button class="button button-primary button-small" type="button" data-action="choose-backup-snapshot" data-' + scope + '-id="' + esc(id) + '">' + esc(remediation.label) + "</button>";
    if (remediation.kind === "media" || remediation.kind === "drive") return '<a class="button button-primary button-small" href="' + esc(remediation.href) + '">' + esc(remediation.label) + "</a>";
    if (remediation.kind === "close") return '<button class="button button-primary button-small" type="button" data-action="close-modal">' + esc(remediation.label) + "</button>";
    return "";
  }

  function sourceBrowserEntryKind(entry) {
    if (entry && (entry.symlink === true || entry.is_symlink === true)) return "symlink";
    const kind = String(pick(entry, "kind", "entry_type", "type") || "").toLowerCase();
    if (entry && entry.is_directory === true || ["directory", "dir", "folder"].includes(kind)) return "directory";
    if (["symlink", "link", "symbolic_link"].includes(kind)) return "symlink";
    if (["file", "regular", "regular_file"].includes(kind)) return "file";
    return "other";
  }

  function sourceBrowserJoin(parent, name) {
    return [String(parent || "").replace(/\/+$/, ""), String(name || "").replace(/^\/+/, "")]
      .filter(Boolean)
      .join("/");
  }

  function sourceBrowserParent(path) {
    const parts = String(path || "").split("/").filter(Boolean);
    parts.pop();
    return parts.join("/");
  }

  function sourceBrowserSnapshotPath(path) {
    const segments = String(path || "").split("/").filter(Boolean);
    return segments.some((segment, index) => segment === ".zfs" && segments[index + 1] === "snapshot" && Boolean(segments[index + 2]));
  }

  function sourceSnapshotScope(path) {
    const parts = String(path || "").split("/");
    const index = parts.findIndex((part, i) => part === ".zfs" && parts[i + 1] === "snapshot");
    if (index < 0 || !parts[index + 2]) return null;
    return {
      directory: parts.slice(0, index + 2).join("/"),
      snapshot: parts[index + 2],
      folder: parts.slice(index + 3).join("/")
    };
  }

  // Directory mtimes describe the source tree, not ZFS snapshot creation.
  // Only compare unambiguous TrueNAS-style dates in the names themselves.
  function snapshotNameTimestamp(name) {
    const match = String(name || "").match(/(?:^|[-_])(\d{4})-(\d{2})-(\d{2})[_T](\d{2})[-:](\d{2})(?:[-:](\d{2}))?$/);
    if (!match) return null;
    const [, year, month, day, hour, minute, second] = match.map(Number);
    const value = new Date(Date.UTC(year, month - 1, day, hour, minute, second || 0));
    if (value.getUTCFullYear() !== year || value.getUTCMonth() + 1 !== month || value.getUTCDate() !== day
      || value.getUTCHours() !== hour || value.getUTCMinutes() !== minute || value.getUTCSeconds() !== (second || 0)) return null;
    return value.getTime();
  }

  function snapshotSuggestion(directory, entries, truncated, previous) {
    if (truncated || !/(^|\/)\.zfs\/snapshot$/.test(directory)) return null;
    const choices = entries.filter((entry) => sourceBrowserEntryKind(entry) === "directory" && entry.navigable !== false
      && entry.path === sourceBrowserJoin(directory, entry.name) && !entry.name.includes("/"));
    const dated = choices.map((entry) => ({ entry, time: snapshotNameTimestamp(entry.name) }))
      .filter((choice) => choice.time !== null).sort((a, b) => b.time - a.time);
    if (dated.length > 1 && dated[0].time === dated[1].time) return null;
    const choice = dated.length ? dated[0].entry : choices.length === 1 ? choices[0] : null;
    if (!choice) return null;
    const prior = previous && previous.directory === directory ? previous : null;
    if (prior && choice.name === prior.snapshot) return null;
    return { path: sourceBrowserJoin(choice.path, prior && prior.folder), title: choices.length === 1 ? "Only snapshot" : "Latest dated snapshot by name" };
  }

  function sourceBrowserShortcuts(currentPath, entries, truncated) {
    if (sourceBrowserTarget.inputId !== "backup-source-subpath" || sourceBrowserSnapshotPath(currentPath)) return "";
    const previous = sourceBrowserTarget.previous;
    if (/(^|\/)\.zfs\/snapshot$/.test(currentPath)) {
      const suggestion = snapshotSuggestion(currentPath, entries, truncated, previous);
      if (!suggestion) return "";
      return '<div class="snapshot-shortcut"><div><strong>' + esc(suggestion.title) + '</strong><code>' + esc(suggestion.path) + '</code></div><button type="button" class="button button-small button-primary" data-action="use-snapshot" data-path="' + esc(suggestion.path) + '">Use this snapshot</button></div>';
    }
    const atZfs = /(^|\/)\.zfs$/.test(currentPath);
    if (!atZfs && !entries.some((entry) => entry.name === ".zfs" && sourceBrowserEntryKind(entry) === "directory")) return "";
    const path = sourceBrowserJoin(currentPath, atZfs ? "snapshot" : ".zfs/snapshot");
    return '<div class="snapshot-shortcut"><div><strong>Back up this dataset</strong><small>Choose a snapshot or a folder within it.</small></div><button type="button" class="button button-small button-primary" data-action="source-browser-navigate" data-path="' + esc(path) + '">View snapshots</button></div>';
  }

  function sourceBrowserBreadcrumbs(path) {
    const segments = String(path || "").split("/").filter(Boolean);
    const crumbs = ['<button class="source-browser-crumb" type="button" data-action="source-browser-navigate" data-path="" aria-label="Open source root"><span aria-hidden="true">⌂</span><span>source</span></button>'];
    let accumulated = "";
    segments.forEach((segment) => {
      accumulated = sourceBrowserJoin(accumulated, segment);
      crumbs.push('<span class="source-browser-separator" aria-hidden="true">/</span><button class="source-browser-crumb" type="button" data-action="source-browser-navigate" data-path="' + esc(accumulated) + '">' + esc(segment) + "</button>");
    });
    return crumbs.join("");
  }

  function sourceBrowserEntry(entry, currentPath) {
    const kind = sourceBrowserEntryKind(entry);
    const name = String(pick(entry, "name", "display_name") || "Unnamed entry");
    const path = String(pick(entry, "path", "relative_path") || sourceBrowserJoin(currentPath, name));
    const modified = pick(entry, "modified_at", "mtime", "last_modified");
    const size = pick(entry, "size_bytes", "size");
    const readOnly = entry && (entry.read_only === true || entry.readonly === true);
    const icon = kind === "directory" ? "▰" : kind === "symlink" ? "↗" : kind === "file" ? "▤" : "?";
    const typeLabel = kind === "directory" ? "Folder" : kind === "symlink" ? "Symbolic link" : kind === "file" ? "File" : "Unsupported object";
    const facts = [typeLabel];
    if (kind === "file" && size !== null && size !== undefined) facts.push(bytes(size));
    if (modified) facts.push(label(modified));
    if (readOnly) facts.push("Read only");
    const nameControl = kind === "directory"
      ? '<button class="source-browser-name" type="button" data-action="source-browser-navigate" data-path="' + esc(path) + '" aria-label="Open folder ' + esc(name) + '"><strong>' + esc(name) + "</strong><small>" + esc(facts.join(" · ")) + "</small></button>"
      : '<div class="source-browser-name"><strong>' + esc(name) + "</strong><small>" + esc(facts.join(" · ")) + "</small></div>";
    const action = kind === "directory"
      ? '<span class="source-browser-open" aria-hidden="true">›</span>'
      : kind === "symlink" ? '<span class="source-browser-entry-note">Not followed</span>' : kind === "file" ? '<span class="source-browser-entry-note">Included with folder</span>' : '<span class="source-browser-entry-note">Backup will reject</span>';
    return '<div class="source-browser-entry ' + esc(kind) + '" role="listitem"><span class="source-browser-icon" aria-hidden="true">' + icon + '</span>' + nameControl + '<div class="source-browser-entry-action">' + action + "</div></div>";
  }

  function renderSourceBrowser(payload, requestedPath) {
    const panel = document.getElementById(sourceBrowserTarget.panelId);
    if (!panel) return;
    const hasCurrent = payload && Object.prototype.hasOwnProperty.call(payload, "current_path");
    const currentPath = String(hasCurrent ? payload.current_path : pick(payload, "path", "relative_path") || requestedPath || "");
    const rawEntries = payload && Array.isArray(payload.entries) ? payload.entries : payload && Array.isArray(payload.items) ? payload.items : [];
    const entries = rawEntries.slice().sort((left, right) => {
      const order = { directory: 0, file: 1, symlink: 2, other: 3 };
      const kindDifference = order[sourceBrowserEntryKind(left)] - order[sourceBrowserEntryKind(right)];
      if (kindDifference) return kindDifference;
      return String(pick(left, "name", "display_name") || "").localeCompare(String(pick(right, "name", "display_name") || ""), undefined, { numeric: true, sensitivity: "base" });
    });
    const payloadReadOnly = payload && (payload.read_only ?? payload.current_read_only ?? payload.readonly);
    const truncated = payload && payload.truncated === true;
    const entryLimit = Number(pick(payload, "entry_limit")) || entries.length;
    sourceBrowserPath = currentPath;
    sourceBrowserReadOnly = typeof payloadReadOnly === "boolean" ? payloadReadOnly : null;
    const snapshot = payload && (payload.is_snapshot === true || payload.snapshot === true) || sourceBrowserSnapshotPath(currentPath);
    const backupPlanSelection = sourceBrowserTarget.inputId === "backup-source-subpath";
    // Browsing is selection assistance, not the authority for plan creation.
    // Operational plans require a named ZFS snapshot, while the create-plan
    // endpoint remains authoritative for containment and read-only mount state.
    sourceBrowserSelectable = Boolean(currentPath) && (!backupPlanSelection || snapshot);
    const parentPath = payload && Object.prototype.hasOwnProperty.call(payload, "parent_path") ? payload.parent_path : (currentPath ? sourceBrowserParent(currentPath) : null);
    const scopeBadge = snapshot
      ? '<span class="source-browser-scope snapshot"><span aria-hidden="true">◆</span> ZFS snapshot</span>'
      : backupPlanSelection
        ? '<span class="source-browser-scope caution"><span aria-hidden="true">i</span> Open a ZFS snapshot</span>'
        : sourceBrowserReadOnly === true
        ? '<span class="source-browser-scope readonly"><span aria-hidden="true">✓</span> Read-only source</span>'
        : '<span class="source-browser-scope caution"><span aria-hidden="true">i</span> Checked when saved</span>';
    const empty = backupPlanSelection && /(^|\/)\.zfs\/snapshot$/.test(currentPath)
      ? '<div class="source-browser-empty"><strong>No snapshots visible</strong><small>Create or expose a snapshot for this dataset on TrueNAS. Keep it available through verification.</small><button class="button button-small" type="button" data-action="source-browser-navigate" data-path="' + esc(currentPath) + '">Check again</button></div>'
      : '<div class="source-browser-empty"><span aria-hidden="true">□</span><strong>This directory is empty</strong><small>Choose another folder or select this empty folder.</small></div>';
    const partialWarning = truncated
      ? '<div class="notice warning source-browser-partial"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Showing the first ' + esc(entryLimit) + ' entries in this folder</strong><span>This is a partial browser view. The folder is still selectable, you can type a known snapshot path in the field, and the backup itself has no TapeScale total file-count limit.</span></div></div>'
      : "";
    const selectionBlocker = !currentPath
      ? "Open a folder below the source root first."
      : backupPlanSelection && !snapshot
        ? "Open a folder inside .zfs/snapshot/<snapshot-name> before selecting it."
        : "";
    panel.innerHTML = '<div class="source-browser-toolbar"><button class="icon-button source-browser-up" type="button" data-action="source-browser-navigate" data-path="' + esc(parentPath || "") + '" aria-label="Open parent directory"' + (currentPath ? "" : " disabled") + '>↑</button><nav class="source-browser-breadcrumbs" aria-label="Source path">' + sourceBrowserBreadcrumbs(currentPath) + '</nav><button class="icon-button" type="button" data-action="close-source-browser" aria-label="Close source browser">&times;</button></div><div class="source-browser-context"><div><span>Browsing</span><code>/source' + (currentPath ? "/" + esc(currentPath) : "") + '</code></div>' + scopeBadge + '</div>' + sourceBrowserShortcuts(currentPath, entries, truncated) + partialWarning + '<div class="source-browser-column-head" aria-hidden="true"><span>Name</span><span>Open</span></div><div class="source-browser-entries" role="list" aria-label="Files and directories in ' + esc(currentPath || "source root") + '">' + (entries.length ? entries.map((entry) => sourceBrowserEntry(entry, currentPath)).join("") : empty) + '</div><div class="source-browser-footer"><div class="source-browser-selection"><span>Selected folder</span><strong>' + esc(currentPath || "Open a folder to select it") + '</strong><small>' + esc(sourceBrowserSelectable ? "Everything inside this folder will be included in the Full backup." : selectionBlocker) + '</small></div><button class="button button-primary" type="button" data-action="select-source-directory"' + (sourceBrowserSelectable ? "" : ' disabled title="' + esc(selectionBlocker) + '"') + '>Select this folder</button></div><p class="source-browser-live" id="source-browser-live" role="status" aria-live="polite">' + esc(entries.length + (truncated ? "+ entries available; partial view loaded" : " entries loaded")) + "</p>";
  }

  async function loadSourceBrowser(path, focusEntries, selectSnapshot) {
    const panel = document.getElementById(sourceBrowserTarget.panelId);
    if (!panel) return;
    const requestNumber = ++sourceBrowserRequest;
    const requestedPath = String(path || "");
    sourceBrowserSelectable = false;
    panel.innerHTML = '<div class="source-browser-loading" role="status"><span class="spinner" aria-hidden="true"></span><strong>Opening folder…</strong><small>/source' + (requestedPath ? "/" + esc(requestedPath) : "") + "</small></div>";
    try {
      const query = requestedPath ? "?path=" + encodeURIComponent(requestedPath) : "";
      const payload = await request(sourceBrowserEndpoint + query);
      if (requestNumber !== sourceBrowserRequest || !panel.isConnected || panel.hidden) return;
      if (selectSnapshot && (payload?.current_path !== requestedPath || !sourceBrowserSnapshotPath(requestedPath) || payload.selectable === false)) {
        throw new Error("The selected snapshot folder is unavailable. Choose an accessible folder.");
      }
      renderSourceBrowser(payload || {}, requestedPath);
      if (selectSnapshot) {
        selectSourceDirectory();
        return;
      }
      if (focusEntries) {
        const firstEntry = panel.querySelector("button.source-browser-name, .source-browser-entry button, .source-browser-up:not([disabled]), .source-browser-crumb");
        if (firstEntry) firstEntry.focus();
      }
    } catch (error) {
      if (requestNumber !== sourceBrowserRequest || !document.getElementById(sourceBrowserTarget.panelId)) return;
      panel.innerHTML = '<div class="source-browser-error" role="alert"><span aria-hidden="true">!</span><div><strong>Could not open this directory</strong><p>' + esc(errorMessage(error)) + '</p><button class="button button-quiet button-small" type="button" data-action="source-browser-navigate" data-path="' + esc(requestedPath) + '">Try again</button><button class="button button-quiet button-small" type="button" data-action="source-browser-navigate" data-path="' + esc(sourceBrowserParent(requestedPath)) + '">Parent folder</button><button class="button button-quiet button-small" type="button" data-action="source-browser-navigate" data-path="">Browse from root</button></div></div>';
    }
  }

  function openSourceBrowser(targetKind, previous) {
    sourceBrowserTarget = targetKind === "recovery"
      ? { inputId: "recovery-source-subpath", panelId: "recovery-source-browser", summaryId: "recovery-source-selection", nameId: "recovery-profile-name" }
      : { inputId: "backup-source-subpath", panelId: "backup-source-browser", summaryId: "backup-source-selection", nameId: "backup-profile-name", previous };
    const panel = document.getElementById(sourceBrowserTarget.panelId);
    const input = document.getElementById(sourceBrowserTarget.inputId);
    const toggle = document.querySelector('[data-action="open-source-browser"][data-browser-target="' + (targetKind === "recovery" ? "recovery" : "backup") + '"]');
    if (!panel || !input) return;
    panel.hidden = false;
    if (toggle) toggle.setAttribute("aria-expanded", "true");
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("source-browser-modal");
    loadSourceBrowser(previous ? previous.directory : input.value.trim(), !previous);
  }

  function closeSourceBrowser() {
    sourceBrowserRequest += 1;
    const panel = document.getElementById(sourceBrowserTarget.panelId);
    const toggle = document.querySelector('[data-action="open-source-browser"][aria-controls="' + sourceBrowserTarget.panelId + '"]');
    if (panel) panel.hidden = true;
    if (toggle) {
      toggle.setAttribute("aria-expanded", "false");
      toggle.focus();
    }
  }

  function selectSourceDirectory() {
    const input = document.getElementById(sourceBrowserTarget.inputId);
    const summary = document.getElementById(sourceBrowserTarget.summaryId);
    if (!input || !sourceBrowserPath || !sourceBrowserSelectable) return;
    input.value = sourceBrowserPath;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    if (summary) {
      summary.hidden = false;
      summary.innerHTML = '<span aria-hidden="true">✓</span><div><strong>Folder selected</strong><code>/source/' + esc(sourceBrowserPath) + '</code><small>' + (sourceBrowserSnapshotPath(sourceBrowserPath) ? "ZFS snapshot selected. TapeScale will verify read-only access when you save." : "TapeScale will verify containment and read-only access when you save.") + "</small></div>";
    }
    closeSourceBrowser();
    const name = document.getElementById(sourceBrowserTarget.nameId);
    const scope = sourceSnapshotScope(sourceBrowserPath);
    if (scope && name && sourceBrowserTarget.inputId === "backup-source-subpath" && (!name.value.trim() || name.value === name.dataset.suggested)) {
      const folder = scope.folder || scope.directory.replace(/\/?\.zfs\/snapshot$/, "");
      name.value = [folder.split("/").pop(), scope.snapshot].filter(Boolean).join(" · ").slice(0, 128);
      name.dataset.suggested = name.value;
    }
    if (name && !name.value.trim()) name.focus();
  }

  function openBackupProfile(profileId) {
    const profile = state.data.backupProfiles.find((item) => recordId(item) === profileId);
    const previous = sourceSnapshotScope(pick(profile, "source_subpath", "source_path", "logical_root"));
    const timezone = (() => {
      try {
        return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
      } catch (_) {
        return "UTC";
      }
    })();
    const poolOptions = ['<option value="">No fixed pool</option>'].concat(state.data.mediaPools.filter((pool) => pick(pool, "purpose") !== "cleaning").map((pool) => '<option value="' + esc(recordId(pool)) + '">' + esc(label(pick(pool, "name"))) + " · " + esc(human(pick(pool, "purpose") || "routine")) + "</option>"));
    const body = [
      '<form id="backup-profile-form" data-timezone="' + esc(timezone) + '">',
      '<div class="backup-boundary"><span aria-hidden="true">1</span><div><strong>Choose an existing snapshot</strong><p>Everything inside the selected folder is written together. Choosing it does not touch a tape.</p></div></div>',
      '<div class="form-grid">',
      '<div class="form-field full"><label for="backup-profile-name">Backup name</label><input class="input" id="backup-profile-name" name="name" maxlength="128" required placeholder="Sports archive snapshot"></div>',
      '<div class="form-field full backup-source-field"><label for="backup-source-subpath">Snapshot folder to back up</label><div class="source-browser-input"><input class="input input-mono" id="backup-source-subpath" name="source_subpath" maxlength="512" required autocomplete="off" placeholder="Choose a ZFS snapshot folder"><button class="button button-primary" type="button" data-action="open-source-browser" data-browser-target="backup" aria-controls="backup-source-browser" aria-expanded="false"><span aria-hidden="true">▰</span> Choose folder</button></div><small>Choose a folder inside <code>.zfs/snapshot/&lt;snapshot-name&gt;</code>. TapeScale verifies containment and read-only mount state when you save.</small><div class="source-browser-selected" id="backup-source-selection" hidden></div></div>',
      '<section class="backup-source-browser" id="backup-source-browser" aria-label="Source file browser" hidden></section>',
      '<div class="form-field"><label for="backup-retention-days">Keep completed backups for</label><div class="input-suffix"><input class="input" id="backup-retention-days" name="retention_days" type="number" min="1" max="36500" value="28" required><span>days</span></div></div>',
      '<div class="form-field"><label for="backup-media-pool">Tape pool <small>(optional)</small></label><select class="select" id="backup-media-pool" name="media_pool_id">' + poolOptions.join("") + '</select></div>',
      '<div class="form-field"><label for="backup-compression">Compression</label><select class="select" id="backup-compression" name="compression_mode"><option value="auto" selected>Automatic · Zstandard fast (recommended)</option><option value="zstd">Zstandard · fast</option><option value="lz4">LZ4 · fastest</option><option value="gzip">GZIP · compatible</option><option value="none">None</option></select><small>Automatic uses Zstandard level 1. LZ4 favors maximum packing speed; GZIP favors compatibility. Already-compressed files may not shrink.</small></div>',
      '<input type="hidden" name="data_delivery" value="disk_spool">',
      '<div class="form-field full backup-boundary info"><span aria-hidden="true">2</span><div><strong>Bounded disk buffer, any archive size</strong><p>DAR builds independently tested archive packs inside fixed ready/low/high-water limits. TapeScale streams complete packs at safe tape-file boundaries and reclaims each disk pack after its tape files close. The containing tape still requires complete physical readback.</p></div></div>',
      '<input type="hidden" id="backup-media-spanning" name="spanning_enabled" value="true">',
      '<div class="form-field"><label>Archive size</label><div class="static-field backup-span-option"><strong>Multi-tape automatically</strong><small>TapeScale closes at a complete pack boundary and asks for another prepared tape whenever the current cartridge is full.</small></div></div>',
      '<div class="form-field full"><div class="backup-plan-summary" id="backup-plan-summary"><span aria-hidden="true">✓</span><div><strong>Full backup · Zstandard fast · bounded rolling staging · spans tapes as needed</strong><small>Build a ready batch, stream complete packs without competing disk seeks, reclaim closed pack files, and request another tape only when needed.</small></div></div></div>',
      '</div>',
      '<p class="notice danger" id="backup-profile-error" role="alert" aria-live="assertive" hidden></p>',
      '<div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Continue to tape</button></div>',
      '</form>'
    ].join("");
    sourceBrowserRequest += 1;
    sourceBrowserPath = "";
    sourceBrowserReadOnly = null;
    sourceBrowserSelectable = false;
    sourceBrowserTarget = { inputId: "backup-source-subpath", panelId: "backup-source-browser", summaryId: "backup-source-selection", nameId: "backup-profile-name" };
    openModal("Choose snapshot to back up", body);
    const form = document.querySelector("#backup-profile-form");
    if (previous) {
      const mode = backupCompressionMode(profile);
      if (Array.from(form.elements.compression_mode.options).some((option) => option.value === mode)) form.elements.compression_mode.value = mode;
      if (profile.retention_days) form.elements.retention_days.value = profile.retention_days;
      if (profile.media_pool_id && Array.from(form.elements.media_pool_id.options).some((option) => option.value === profile.media_pool_id)) {
        form.elements.media_pool_id.value = profile.media_pool_id;
      }
    }
    updateBackupProfileOptions(form);
    openSourceBrowser("backup", previous);
  }

  function updateBackupProfileOptions(form) {
    if (!form) return;
    const compression = backupCompressionLabel({ compression_mode: String(form.elements.compression_mode && form.elements.compression_mode.value || "auto") });
    const deliveryMode = String(form.elements.data_delivery && form.elements.data_delivery.value || "disk_spool");
    const delivery = backupDataDeliveryLabel({ data_delivery: deliveryMode });
    const spanning = true;
    const summary = form.querySelector("#backup-plan-summary strong");
    const detail = form.querySelector("#backup-plan-summary small");
    if (summary) summary.textContent = "Full backup · " + compression + " · " + delivery.toLowerCase() + " · " + (spanning ? "spans tapes as needed" : "one tape maximum");
    if (detail) detail.textContent = deliveryMode === "direct"
      ? "This legacy mode is retained only for old profile display; new native backups use bounded rolling staging."
      : "DAR builds independently tested packs in bounded batches. TapeScale alternates pack production and sequential tape drain, reclaims closed pack files, and requires full physical readback before creating a recovery point.";
  }

  async function submitBackupProfile(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#backup-profile-error");
    const source = String(values.get("source_subpath") || "").trim();
    if (!sourceBrowserSnapshotPath(source)) {
      errorBox.textContent = "Choose a folder inside .zfs/snapshot/<snapshot-name>.";
      errorBox.hidden = false;
      const chooser = form.querySelector('[data-action="open-source-browser"]');
      if (chooser) chooser.focus();
      return;
    }
    submit.disabled = true;
    submit.textContent = "Checking snapshot…";
    errorBox.hidden = true;
    try {
      const response = await request(endpoints.backupProfiles, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          name: String(values.get("name") || "").trim(),
          source_subpath: source,
          media_pool_id: String(values.get("media_pool_id") || "") || null,
          compression_mode: String(values.get("compression_mode") || "auto"),
          data_delivery: String(values.get("data_delivery") || "disk_spool"),
          spanning_enabled: true,
          schedule_timezone: form.dataset.timezone || "UTC",
          schedule_enabled: false,
          retention_days: Number(values.get("retention_days")),
          requested_by_label: "Web operator"
        })
      });
      const profile = response && (response.profile || response);
      rememberBackupProfile(profile);
      await loadOne("backupProfiles");
      updateChrome();
      render();
      openStartBackup(recordId(profile));
      toast("Snapshot saved", "Now choose the loaded tape. No tape has been written yet.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Continue to tape";
    }
  }

  function backupCapacityPlan(readiness) {
    const plan = objectValue(readiness, "capacity_plan", "capacity", "archive_estimate");
    const logicalRaw = pick(plan, "logical_bytes", "source_bytes", "estimated_logical_bytes") ?? pick(readiness, "logical_bytes", "source_bytes");
    const estimatedMediaRaw = pick(plan, "estimated_media_bytes", "encoded_bytes", "estimated_encoded_bytes");
    const tapeCapacityRaw = pick(plan, "tape_capacity_bytes", "usable_bytes_per_tape", "cartridge_capacity_bytes");
    const estimatedTapesRaw = pick(plan, "estimated_tapes", "minimum_tapes", "tapes_required");
    const logicalBytes = logicalRaw === null ? Number.NaN : Number(logicalRaw);
    const estimatedMediaBytes = estimatedMediaRaw === null ? Number.NaN : Number(estimatedMediaRaw);
    const tapeCapacityBytes = tapeCapacityRaw === null ? Number.NaN : Number(tapeCapacityRaw);
    const estimatedTapes = estimatedTapesRaw === null ? Number.NaN : Number(estimatedTapesRaw);
    return {
      logicalBytes: Number.isFinite(logicalBytes) && logicalBytes >= 0 ? logicalBytes : null,
      estimatedMediaBytes: Number.isFinite(estimatedMediaBytes) && estimatedMediaBytes >= 0 ? estimatedMediaBytes : null,
      tapeCapacityBytes: Number.isFinite(tapeCapacityBytes) && tapeCapacityBytes > 0 ? tapeCapacityBytes : null,
      estimatedTapes: Number.isInteger(estimatedTapes) && estimatedTapes > 0 ? estimatedTapes : null
    };
  }

  function renderBackupCapacityPlan(readiness, readyTapeCount, spanning) {
    const plan = backupCapacityPlan(readiness);
    const estimate = plan.estimatedTapes ? plan.estimatedTapes + " tape" + (plan.estimatedTapes === 1 ? "" : "s") : "Determined while writing";
    const facts = [
      ["Estimated tapes", estimate],
      ["Prepared now", readyTapeCount + " tape" + (readyTapeCount === 1 ? "" : "s")],
      ["Snapshot data", plan.logicalBytes === null ? "Measured during scan" : bytes(plan.logicalBytes)],
      ["Estimated on tape", plan.estimatedMediaBytes === null ? "Depends on compression" : bytes(plan.estimatedMediaBytes)]
    ];
    const blocked = !spanning && plan.estimatedTapes && plan.estimatedTapes > 1;
    return '<section class="backup-capacity-plan' + (blocked || !spanning ? " warning" : "") + '"><div class="backup-capacity-head"><span aria-hidden="true">' + (blocked || !spanning ? "!" : "▦") + '</span><div><strong>' + (blocked ? "This snapshot is unlikely to fit one tape" : spanning ? "Archive capacity plan" : "Single-tape archive plan") + '</strong><p>Estimates are planning guidance, not a guaranteed fit. Actual tape use depends on file mix, hardware compression, media condition, and engine overhead.</p></div></div><div class="backup-capacity-facts">' + facts.map(([name, value]) => '<div><span>' + esc(name) + '</span><strong>' + esc(value) + '</strong></div>').join("") + '</div>' + (spanning ? '<p class="backup-capacity-action">If another tape is needed, the run pauses safely and asks you to load and authorize the next prepared tape.</p>' : '<p class="backup-capacity-action">This saved plan cannot continue onto another tape. To remove that ceiling, create a new backup plan for this snapshot with media spanning enabled.</p>') + '</section>';
  }

  async function openStartBackup(profileId, options) {
    const profile = state.data.backupProfiles.find((item) => recordId(item) === profileId);
    if (!profile) return;
    const token = ++state.backupReadinessModalToken;
    openModal("Start backup", '<div class="source-browser-loading" role="status"><span class="spinner" aria-hidden="true"></span><strong>Checking the loaded drive and tape…</strong><small>No backup request or tape write has started.</small></div>');
    let readiness;
    try {
      readiness = await loadBackupMediaReadiness("profile", profileId);
    } catch (error) {
      if (token !== state.backupReadinessModalToken || modalLayer.hidden) return;
      const body = '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not check tape readiness</strong><span>' + esc(errorMessage(error)) + '</span></div></div><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Close</button><button class="button button-primary" type="button" data-action="refresh-backup-readiness" data-profile-id="' + esc(profileId) + '">Try again</button></div>';
      openModal("Start backup", body);
      return;
    }
    if (token !== state.backupReadinessModalToken || modalLayer.hidden) return;
    const source = pick(profile, "source_subpath", "source_path", "logical_root");
    const requiredPoolId = String(pick(profile, "media_pool_id") || "");
    const readinessKey = backupReadinessKey("profile", profileId);
    const idempotencyKey = operationKey("manual-backup");
    const pairs = readiness.candidates;
    const driveCandidates = pairs.filter((candidate, index) => pairs.findIndex((item) => String(pick(item, "drive_id")) === String(pick(candidate, "drive_id"))) === index);
    const drives = driveCandidates.map(backupCandidateDrive);
    const initial = options || {};
    const initialPair = pairs.length === 1 ? pairs[0] : null;
    const readyTapeCount = new Set(pairs.map((candidate) => String(pick(candidate, "cartridge_id") || "")).filter(Boolean)).size;
    const compression = backupCompressionLabel(profile);
    const delivery = backupDataDeliveryLabel(profile);
    const spanning = backupSpanningEnabled(profile);
    const capacityPlan = backupCapacityPlan(readiness);
    const estimatedTapes = capacityPlan.estimatedTapes ? capacityPlan.estimatedTapes + " estimated" : "As needed";
    const initialDrive = drives.find((drive) => recordId(drive) === String(initial.driveId || "")) || (drives.length === 1 ? drives[0] : initialPair ? backupCandidateDrive(initialPair) : null);
    const initialCandidates = initialDrive ? pairs.filter((candidate) => String(pick(candidate, "drive_id")) === recordId(initialDrive)) : [];
    const initialMedia = initialCandidates.map(backupCandidateMedia).find((item) => recordId(item) === String(initial.cartridgeId || "")) || (initialCandidates.length === 1 ? backupCandidateMedia(initialCandidates[0]) : null);
    const driveOptions = drives.map((drive) => '<option value="' + esc(recordId(drive)) + '"' + (initialDrive && recordId(initialDrive) === recordId(drive) ? " selected" : "") + '>' + esc(label(pick(drive, "model", "stable_id", "observed_path"))) + " · " + esc(label(pick(drive, "observed_path"))) + "</option>").join("");
    const mediaOptions = initialCandidates.map(backupCandidateMedia).map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (initialMedia && recordId(initialMedia) === recordId(item) ? " selected" : "") + '>' + esc(mediaName(item)) + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>").join("");
    const blocked = pairs.length === 0;
    const remediation = backupReadinessRemediation(readiness);
    const primaryAction = backupReadinessAction(remediation, "profile", profileId);
    const readinessPanel = blocked
      ? '<div class="backup-readiness blocked"><span aria-hidden="true">!</span><div><strong>' + esc(remediation.heading) + '</strong><p>' + esc(backupServerReadinessMessage(readiness)) + '</p><div class="backup-readiness-actions">' + primaryAction + '<button class="button button-quiet button-small" type="button" data-action="refresh-backup-readiness" data-profile-id="' + esc(profileId) + '">Check again</button></div></div></div>'
      : '<div class="backup-readiness ready"><span aria-hidden="true">✓</span><div><strong>' + readyTapeCount + " backup-ready tape" + (readyTapeCount === 1 ? "" : "s") + ' found</strong><p>' + (initialCandidates.length === 1 ? "TapeScale read the loaded tape ID and selected its matching inventory record." : "Choose a drive. TapeScale uses the internal ID it reads from the loaded tape; blank or legacy media must be prepared once first.") + '</p></div></div>';
    const driveField = drives.length === 1 && initialDrive
      ? '<div class="form-field full"><label>Loaded tape drive</label><div class="static-field" data-backup-selected-drive><strong>' + esc(label(pick(initialDrive, "model", "stable_id", "observed_path"))) + '</strong><small>' + esc(label(pick(initialDrive, "observed_path", "stable_id"))) + '</small></div><select id="start-backup-drive" name="drive_id" required hidden><option value="' + esc(recordId(initialDrive)) + '" selected>' + esc(label(pick(initialDrive, "model", "stable_id"))) + '</option></select></div>'
      : '<div class="form-field full"><label for="start-backup-drive">Loaded tape drive</label><select class="select" id="start-backup-drive" name="drive_id" required><option value="">Choose drive</option>' + driveOptions + '</select></div>';
    const mediaField = initialCandidates.length === 1 && initialMedia
      ? '<div class="form-field full"><label>Loaded scratch tape</label><div class="static-field" data-backup-selected-tape><strong>' + esc(mediaName(initialMedia)) + '</strong><small>' + esc(label(pick(initialMedia, "media_format", "media_generation"))) + '</small></div><select id="start-backup-cartridge" name="cartridge_id" required hidden><option value="' + esc(recordId(initialMedia)) + '" data-label="' + esc(mediaName(initialMedia)) + '" selected>' + esc(mediaName(initialMedia)) + '</option></select></div>'
      : '<div class="form-field full"><label for="start-backup-cartridge">Loaded scratch tape</label><select class="select" id="start-backup-cartridge" name="cartridge_id" required><option value="">Choose tape</option>' + mediaOptions + '</select></div>';
    const body = [
      '<form id="start-backup-form" data-profile-id="' + esc(profileId) + '" data-readiness-key="' + esc(readinessKey) + '" data-required-pool-id="' + esc(requiredPoolId) + '" data-idempotency-key="' + esc(idempotencyKey) + '" data-single-drive="' + (drives.length === 1 ? "true" : "false") + '" data-single-media="' + (initialCandidates.length === 1 ? "true" : "false") + '">',
      '<ol class="backup-start-steps" aria-label="Start backup steps"><li class="done"><span>✓</span><strong>Snapshot</strong></li><li class="done"><span>✓</span><strong>Tape</strong></li><li class="active"><span>3</span><strong>Erase & start</strong></li></ol>',
      '<div class="backup-boundary"><span aria-hidden="true">◆</span><div><strong>' + esc(backupProfileName(profile)) + '</strong><p><code>' + esc(label(source)) + '</code></p></div></div>',
      '<div class="backup-start-facts"><div><span>Backup</span><strong>Full</strong></div><div><span>Compression</span><strong>' + esc(compression) + '</strong></div><div><span>Delivery</span><strong>' + esc(delivery) + '</strong></div><div><span>Estimated tapes</span><strong>' + esc(spanning ? estimatedTapes : "One maximum") + '</strong></div><div><span>Verification</span><strong>Complete readback</strong></div><div><span>Retention</span><strong>' + esc(count(pick(profile, "retention_days")) || 28) + ' days</strong></div></div>',
      renderBackupCapacityPlan(readiness, readyTapeCount, spanning),
      readinessPanel,
      '<div class="form-grid backup-tape-choice"' + (blocked ? " hidden" : "") + '>' + driveField + mediaField + '</div>',
      blocked ? "" : '<div class="notice warning backup-encryption-warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>This archive is not encrypted</strong><span>Do not use this workflow for sensitive data until encryption and independent key recovery are enabled.</span></div></div>',
      blocked ? "" : '<div class="backup-boundary danger"><span aria-hidden="true">!</span><div><strong>The selected tape will be erased</strong><p>The button below is the destructive confirmation. TapeScale will recheck the drive, tape, holds, qualification, and source before writing.</p></div></div>',
      '<p class="notice danger" id="start-backup-error" role="alert" aria-live="assertive" hidden></p>',
      '<div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button button-danger" type="submit"' + (blocked ? " disabled" : "") + '>' + (initialMedia ? "Erase " + esc(mediaName(initialMedia)) + " and start backup" : "Choose a tape to start") + '</button></div>',
      '</form>'
    ].join("");
    openModal("Start backup", body);
    updateStartBackupTape(document.querySelector("#start-backup-form"));
  }

  function updateStartBackupTape(form) {
    if (!form) return;
    const driveSelect = form.elements.drive_id;
    const cartridgeSelect = form.elements.cartridge_id;
    const submit = form.querySelector('[type="submit"]');
    if (!driveSelect || !cartridgeSelect || !submit) return;
    const candidates = backupReadinessCandidates(form.dataset.readinessKey);
    const drive = candidates.map(backupCandidateDrive).find((item) => recordId(item) === String(driveSelect.value));
    const previous = String(cartridgeSelect.value || "");
    const eligible = candidates.filter((candidate) => String(pick(candidate, "drive_id")) === String(driveSelect.value)).map(backupCandidateMedia);
    const selected = eligible.some((item) => recordId(item) === previous) ? previous : eligible.length === 1 ? recordId(eligible[0]) : "";
    cartridgeSelect.innerHTML = '<option value="">No uniquely identified tape</option>' + eligible.map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (recordId(item) === selected ? " selected" : "") + '>' + esc(mediaName(item)) + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>").join("");
    cartridgeSelect.disabled = !drive || !eligible.length;
    submit.disabled = !drive || !selected;
    const selectedMedia = eligible.find((item) => recordId(item) === selected);
    const staticTape = form.querySelector("[data-backup-selected-tape]");
    if (staticTape && selectedMedia) staticTape.innerHTML = '<strong>' + esc(mediaName(selectedMedia)) + '</strong><small>' + esc(label(pick(selectedMedia, "media_format", "media_generation"))) + '</small>';
    submit.textContent = selectedMedia ? "Erase " + mediaName(selectedMedia) + " and start backup" : "Choose a tape to start";
  }

  function backupModalSubmissionCurrent(form, token) {
    return token === state.backupReadinessModalToken && !modalLayer.hidden && Boolean(form && form.isConnected);
  }

  async function submitStartBackup(form) {
    const profileId = form.dataset.profileId;
    const token = state.backupReadinessModalToken;
    const driveId = String(form.elements.drive_id && form.elements.drive_id.value || "");
    const cartridgeId = String(form.elements.cartridge_id && form.elements.cartridge_id.value || "");
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#start-backup-error");
    let requestAttempted = false;
    let requestCreated = false;
    submit.disabled = true;
    submit.textContent = "Checking tape…";
    errorBox.hidden = true;
    try {
      const retainedRunId = String(form.dataset.runId || "");
      if (retainedRunId) {
        requestCreated = true;
        state.selectedBackupRunId = retainedRunId;
      } else {
        if (form.dataset.requestAttempted !== "true") {
          const readiness = await loadBackupMediaReadiness("profile", profileId);
          if (!backupModalSubmissionCurrent(form, token)) return;
          const candidate = readiness.candidates.find((item) => String(pick(item, "drive_id")) === driveId && String(pick(item, "cartridge_id")) === cartridgeId);
          if (!candidate) throw new Error(backupServerReadinessMessage(readiness));
        }
        submit.textContent = "Saving request…";
        requestAttempted = true;
        form.dataset.requestAttempted = "true";
        const response = await request(endpoints.backupProfiles + "/" + encodeURIComponent(profileId) + "/runs", {
          method: "POST",
          headers: { Accept: "application/json", "Content-Type": "application/json" },
          body: JSON.stringify({
            idempotency_key: form.dataset.idempotencyKey || operationKey("manual-backup"),
            compression_mode: backupCompressionMode(state.data.backupProfiles.find((profile) => recordId(profile) === profileId)),
            spanning_enabled: backupSpanningEnabled(state.data.backupProfiles.find((profile) => recordId(profile) === profileId)),
            requested_by_label: "Web operator"
          })
        });
        requestCreated = true;
        const run = response && (response.run || response.backup_run || response.request || response);
        rememberBackupRun(run);
        state.selectedBackupRunId = recordId(run);
        form.dataset.runId = state.selectedBackupRunId;
        delete form.dataset.requestAttempted;
      }
      submit.textContent = "Rechecking the selected tape…";
      const runReadiness = await loadBackupMediaReadiness("run", state.selectedBackupRunId);
      if (!backupModalSubmissionCurrent(form, token)) return;
      if (!["assigned", "media_authorized", "media_loaded"].includes(String(runReadiness.state || ""))) {
        const candidate = runReadiness.candidates.find((item) => String(pick(item, "drive_id")) === driveId && String(pick(item, "cartridge_id")) === cartridgeId);
        if (!candidate) throw new Error(backupServerReadinessMessage(runReadiness));
        const exactLabel = String(pick(candidate, "cartridge_label") || "");
        const expectedConfirmation = String(pick(candidate, "required_confirmation") || "");
        if (!exactLabel || !expectedConfirmation) throw new Error("TapeScale did not return an exact destructive authorization for this tape.");
        submit.textContent = "Starting backup…";
        await request(endpoints.backupRuns + "/" + encodeURIComponent(state.selectedBackupRunId) + "/media", {
          method: "POST",
          headers: { Accept: "application/json", "Content-Type": "application/json" },
          body: JSON.stringify({
            drive_id: driveId,
            expected_stable_id: String(pick(candidate, "stable_id") || ""),
            cartridge_id: cartridgeId,
            volume_sequence: 1,
            typed_cartridge_label: exactLabel,
            loaded_media_confirmed: true,
            destructive_overwrite_confirmed: true,
            encryption_deviation_confirmed: true,
            confirmation: expectedConfirmation
          })
        });
      }
      await Promise.all([loadOne("backupRuns"), loadOne("jobs"), loadOne("drives"), loadOne("media"), loadOne("overview")]);
      await loadBackupRunDetail(state.selectedBackupRunId, true);
      if (!backupModalSubmissionCurrent(form, token)) {
        toast("Backup started in background", "The retained request and tape authorization completed.");
        return;
      }
      closeModal();
      const target = "#jobs/" + encodeURIComponent(state.selectedBackupRunId);
      if (location.hash !== target) location.hash = target;
      else render();
      updateChrome();
      scheduleBackupRunPoll();
      toast("Backup started", "TapeScale rechecked the selected drive and tape immediately before authorizing the write.");
    } catch (error) {
      if (!backupModalSubmissionCurrent(form, token)) {
        if (requestAttempted && !requestCreated) toast("Backup request needs review", errorMessage(error));
        return;
      }
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      const selected = state.data.media.find((item) => recordId(item) === cartridgeId);
      submit.textContent = selected ? "Erase " + mediaName(selected) + " and start backup" : "Erase tape and start backup";
    }
  }

  function backupMediaConfirmation(run, cartridgeLabel) {
    const explicit = pick(run, "required_confirmation", "media_confirmation");
    if (explicit) return String(explicit);
    if (backupMediaIsReadback(run)) return "Select the exact archive tape to retrieve the server confirmation.";
    return cartridgeLabel ? "OVERWRITE " + cartridgeLabel + " FOR BACKUP " + recordId(run) : "Select a cartridge.";
  }

  async function openAssignBackupMedia(runId, options) {
    const run = orderedBackupRuns().find((item) => recordId(item) === runId);
    if (!run) return;
    let readbackMedia = backupMediaIsReadback(run);
    let nextMedia = backupNeedsNextMedia(run);
    let volumeSequence = backupNextVolumeSequence(run);
    let modalTitle = readbackMedia ? "Load tape " + volumeSequence + " for readback" : nextMedia ? "Load tape " + volumeSequence : "Confirm first tape and start";
    const token = ++state.backupReadinessModalToken;
    openModal(modalTitle, '<div class="source-browser-loading" role="status"><span class="spinner" aria-hidden="true"></span><strong>Rechecking the loaded drive and tape…</strong><small>' + (readbackMedia ? "The completed archive is paused safely until its exact next tape is loaded for readback." : nextMedia ? "The archive is paused safely at the media boundary." : "The retained backup request is still waiting; nothing has been written.") + '</small></div>');
    let readiness;
    try {
      readiness = await loadBackupMediaReadiness("run", runId);
    } catch (error) {
      if (token !== state.backupReadinessModalToken || modalLayer.hidden) return;
      const body = '<div class="notice danger"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>Could not check tape readiness</strong><span>' + esc(errorMessage(error)) + '</span></div></div><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button button-primary" type="button" data-action="refresh-backup-readiness" data-run-id="' + esc(runId) + '">Try again</button></div>';
      openModal(modalTitle, body);
      return;
    }
    if (token !== state.backupReadinessModalToken || modalLayer.hidden) return;
    const mediaRequest = objectValue(readiness, "media_request");
    const requestedSequence = Number(pick(mediaRequest, "volume_order", "volume_sequence", "media_sequence"));
    if (Number.isInteger(requestedSequence) && requestedSequence > 0) volumeSequence = requestedSequence;
    const mediaPhase = String(pick(mediaRequest, "phase") || "backup_write").toLowerCase();
    readbackMedia = mediaPhase === "full_readback";
    nextMedia = !readbackMedia && (nextMedia || mediaPhase === "next_media" || volumeSequence > 1);
    modalTitle = readbackMedia ? "Load tape " + volumeSequence + " for readback" : nextMedia ? "Load tape " + volumeSequence : "Confirm first tape and start";
    if (["assigned", "media_authorized", "media_loaded"].includes(readiness.state)) {
      closeModal();
      const target = "#jobs/" + encodeURIComponent(runId);
      if (location.hash !== target) location.hash = target;
      return;
    }
    const readinessKey = backupReadinessKey("run", runId);
    const initial = options || {};
    const pairs = readiness.candidates;
    const expectedLabel = String(pick(mediaRequest, "expected_label", "expected_cartridge_label", "cartridge_label") || "");
    const driveCandidates = pairs.filter((candidate, index) => pairs.findIndex((item) => String(pick(item, "drive_id")) === String(pick(candidate, "drive_id"))) === index);
    const readyDrives = driveCandidates.map(backupCandidateDrive);
    const selectedDrive = readyDrives.find((drive) => recordId(drive) === String(initial.driveId || "")) || (readyDrives.length === 1 ? readyDrives[0] : null);
    const eligibleCandidates = selectedDrive ? pairs.filter((candidate) => String(pick(candidate, "drive_id")) === recordId(selectedDrive)) : [];
    const eligibleMedia = eligibleCandidates.map(backupCandidateMedia);
    const expectedMedia = eligibleMedia.find((item) => String(mediaName(item)) === expectedLabel);
    const selectedMedia = (readbackMedia ? expectedMedia : eligibleMedia.find((item) => recordId(item) === String(initial.cartridgeId || ""))) || expectedMedia || (eligibleMedia.length === 1 ? eligibleMedia[0] : null);
    const driveOptions = readyDrives.map((drive) => {
      const stableId = String(pick(drive, "stable_id") || "");
      return '<option value="' + esc(recordId(drive)) + '" data-stable-id="' + esc(stableId) + '"' + (selectedDrive && recordId(selectedDrive) === recordId(drive) ? " selected" : "") + '>' + esc(label(pick(drive, "model", "stable_id"))) + " · " + esc(label(pick(drive, "observed_path"))) + "</option>";
    }).join("");
    const mediaOptions = eligibleMedia.map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (selectedMedia && recordId(selectedMedia) === recordId(item) ? " selected" : "") + '>' + esc(mediaName(item)) + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>").join("");
    const blocked = pairs.length === 0;
    let remediation = backupReadinessRemediation(readiness);
    if (remediation.kind === "prepare" && (readbackMedia || nextMedia)) {
      remediation = { kind: "refresh", heading: readbackMedia ? "Load the requested archive tape" : "Load the next prepared scratch tape" };
    }
    const primaryAction = backupReadinessAction(remediation, "run", runId);
    const blockedNotice = blocked ? '<div class="backup-readiness blocked"><span aria-hidden="true">!</span><div><strong>' + esc(remediation.heading) + '</strong><p>' + esc(backupServerReadinessMessage(readiness)) + '</p><div class="backup-readiness-actions">' + primaryAction + '<button class="button button-quiet button-small" type="button" data-action="refresh-backup-readiness" data-run-id="' + esc(runId) + '">Check again</button></div></div></div>' : "";
    const archiveVolumes = backupRunVolumes(run);
    const volumeAlreadyListed = archiveVolumes.some((volume) => volume.sequence === volumeSequence);
    const volumePlan = archiveVolumes.length ? '<div class="backup-volume-plan"><span>' + (readbackMedia ? "Readback order" : "Archive so far") + '</span><ol>' + archiveVolumes.map((volume) => '<li' + (readbackMedia && volume.sequence === volumeSequence ? ' class="current" aria-current="step"' : "") + '><strong>Tape ' + esc(volume.sequence) + '</strong><code>' + esc(volume.label) + '</code></li>').join("") + (!readbackMedia && !volumeAlreadyListed ? '<li class="next"><strong>Tape ' + esc(volumeSequence) + '</strong><span>' + esc(expectedLabel || "Choose below") + '</span></li>' : "") + '</ol></div>' : "";
    const steps = readbackMedia
      ? '<ol class="backup-start-steps" aria-label="Readback tape steps"><li class="done"><span>✓</span><strong>Archive written</strong></li><li class="' + (blocked ? "active" : "done") + '"><span>' + (blocked ? "2" : "✓") + '</span><strong>Exact tape ' + esc(volumeSequence) + '</strong></li><li' + (blocked ? "" : ' class="active"') + '><span>3</span><strong>Confirm & read</strong></li></ol>'
      : '<ol class="backup-start-steps" aria-label="Start backup steps"><li class="done"><span>✓</span><strong>Snapshot</strong></li><li class="' + (blocked ? "active" : "done") + '"><span>' + (blocked ? "2" : "✓") + '</span><strong>' + (nextMedia ? "Next tape" : "First tape") + '</strong></li><li' + (blocked ? "" : ' class="active"') + '><span>3</span><strong>' + (nextMedia ? "Confirm & continue" : "Confirm & start") + '</strong></li></ol>';
    const boundary = readbackMedia
      ? '<div class="backup-boundary info"><span aria-hidden="true">✓</span><div><strong>Load recorded archive tape ' + esc(volumeSequence) + '</strong><p>Unload and remove the current tape before inserting this one. ' + (expectedLabel ? "The required tape is " + esc(expectedLabel) + ". " : "") + 'TapeScale reads its internal ID and rejects a different tape before this read-only handoff continues.</p></div></div>'
      : '<div class="backup-boundary danger"><span aria-hidden="true">!</span><div><strong>Tape ' + esc(volumeSequence) + ' will be erased</strong><p>' + (nextMedia ? "Unload and remove the previous archive tape before inserting this one. " : "") + (expectedLabel ? "The engine requested label " + esc(expectedLabel) + ". " : "") + (nextMedia ? "This tape becomes the next ordered volume in the existing archive. " : "This tape becomes the first volume in the archive. ") + 'TapeScale checks identity, label, protection, holds, reservation, and setup again before writing.</p></div></div>';
    const fixedDrive = readyDrives.length === 1 && selectedDrive;
    const fixedMedia = selectedMedia && (eligibleMedia.length === 1 || readbackMedia);
    const driveField = fixedDrive
      ? '<div class="form-field full"><label>' + (readbackMedia ? "Tape drive" : "Loaded tape drive") + '</label><div class="static-field"><strong>' + esc(label(pick(selectedDrive, "model", "stable_id"))) + '</strong><small>' + esc(label(pick(selectedDrive, "observed_path", "stable_id"))) + '</small></div><select id="backup-media-drive" name="drive_id" required hidden><option value="' + esc(recordId(selectedDrive)) + '" data-stable-id="' + esc(pick(selectedDrive, "stable_id")) + '" selected>' + esc(label(pick(selectedDrive, "model", "stable_id"))) + '</option></select></div>'
      : '<div class="form-field full"><label for="backup-media-drive">' + (readbackMedia ? "Tape drive" : "Loaded tape drive") + '</label><select class="select" id="backup-media-drive" name="drive_id" required><option value="">Choose drive</option>' + driveOptions + '</select></div>';
    const mediaField = fixedMedia
      ? '<div class="form-field full"><label>' + (readbackMedia ? "Archive tape " + esc(volumeSequence) + " to read" : "Tape " + esc(volumeSequence) + " to erase and use") + '</label><div class="static-field" data-backup-media-fact><strong>' + esc(mediaName(selectedMedia)) + '</strong><small>' + esc(label(pick(selectedMedia, "media_format", "media_generation"))) + '</small></div><select id="backup-media-cartridge" name="cartridge_id" required hidden><option value="' + esc(recordId(selectedMedia)) + '" data-label="' + esc(mediaName(selectedMedia)) + '" selected>' + esc(mediaName(selectedMedia)) + '</option></select></div>'
      : '<div class="form-field full"><label for="backup-media-cartridge">' + (readbackMedia ? "Archive tape " + esc(volumeSequence) + " to read" : "Tape " + esc(volumeSequence) + " to erase and use") + '</label><select class="select" id="backup-media-cartridge" name="cartridge_id" required><option value="">No uniquely identified tape</option>' + mediaOptions + '</select><small>' + (readbackMedia ? "TapeScale enables only the archive tape whose internal ID matches this ordered volume." : "TapeScale enables only the prepared scratch tape whose internal ID it detected. Previously written archive tapes cannot be selected again.") + '</small></div>';
    const mediaFields = '<div class="form-grid"' + (blocked ? " hidden" : "") + '>' + driveField + mediaField + '<div class="form-field full"><small>' + (readbackMedia ? "This handoff is read-only. TapeScale reads the on-tape ID after rewind and blocks a mismatch before backup data is read." : "The destructive button below is the confirmation. TapeScale reads the on-tape ID again immediately before writing.") + '</small></div></div>';
    const selectedMediaLabel = selectedMedia ? mediaName(selectedMedia) : "";
    const submitLabel = readbackMedia
      ? selectedMediaLabel ? "Read detected tape " + selectedMediaLabel : "Load the required tape"
      : selectedMediaLabel ? "Erase " + selectedMediaLabel + (nextMedia ? " and continue archive" : " and start backup") : "Choose a tape to continue";
    const body = [
      '<form id="backup-media-form" data-run-id="' + esc(runId) + '" data-readiness-key="' + esc(readinessKey) + '" data-volume-sequence="' + esc(volumeSequence) + '" data-media-phase="' + esc(mediaPhase) + '">',
      steps,
      boundary,
      volumePlan,
      '<div class="notice warning backup-encryption-warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>This archive is not encrypted</strong><span>' + (readbackMedia ? "Readback does not change the tape, but its contents remain unencrypted." : "Do not use this workflow for sensitive production data until encryption and independent key recovery are enabled.") + '</span></div></div>',
      blockedNotice,
      mediaFields,
      '<p class="notice danger" id="backup-media-error" role="alert" aria-live="assertive" hidden></p>',
      '<div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Finish later</button><button class="button ' + (readbackMedia ? "button-primary" : "button-danger") + '" type="submit"' + (blocked ? " disabled" : "") + '>' + esc(submitLabel) + '</button></div>',
      '</form>'
    ].join("");
    openModal(modalTitle, body);
    updateBackupMediaForDrive(document.querySelector("#backup-media-form"));
  }

  function updateBackupMediaForDrive(form) {
    if (!form) return;
    const driveSelect = form.querySelector('[name="drive_id"]');
    const cartridgeSelect = form.querySelector('[name="cartridge_id"]');
    const submit = form.querySelector('[type="submit"]');
    if (!driveSelect || !cartridgeSelect) return;
    const candidates = backupReadinessCandidates(form.dataset.readinessKey);
    const drive = candidates.map(backupCandidateDrive).find((item) => recordId(item) === driveSelect.value);
    const previous = String(cartridgeSelect.value || "");
    const media = candidates.filter((candidate) => String(pick(candidate, "drive_id")) === String(driveSelect.value)).map(backupCandidateMedia);
    const selected = media.some((item) => recordId(item) === previous) ? previous : media.length === 1 ? recordId(media[0]) : "";
    cartridgeSelect.innerHTML = '<option value="">No uniquely identified tape</option>' + media.map((item) => '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (recordId(item) === selected ? " selected" : "") + '>' + esc(label(mediaName(item))) + " · " + esc(label(pick(item, "media_format", "media_generation"))) + "</option>").join("");
    cartridgeSelect.disabled = !drive || !media.length;
    if (submit) submit.disabled = !selected;
    updateBackupMediaConfirmation(form);
  }

  function updateBackupMediaConfirmation(form) {
    if (!form) return;
    const cartridge = form.querySelector('[name="cartridge_id"]');
    const candidate = backupReadinessCandidates(form.dataset.readinessKey).find((item) => String(pick(item, "drive_id")) === String(form.elements.drive_id && form.elements.drive_id.value || "") && String(pick(item, "cartridge_id")) === String(cartridge && cartridge.value || ""));
    const cartridgeLabel = String(pick(candidate, "cartridge_label") || "");
    const phrase = String(pick(candidate, "required_confirmation") || "");
    const pairKey = String(form.elements.drive_id && form.elements.drive_id.value || "") + ":" + String(cartridge && cartridge.value || "");
    form.dataset.pairKey = pairKey;
    form.dataset.confirmation = cartridgeLabel ? phrase : "";
    const submit = form.querySelector('[type="submit"]');
    const readbackMedia = String(form.dataset.mediaPhase || "") === "full_readback";
    const continuingArchive = !readbackMedia && Number(form.dataset.volumeSequence || 1) > 1;
    if (submit) {
      submit.disabled = !cartridgeLabel;
      submit.textContent = cartridgeLabel
        ? readbackMedia ? "Read detected tape " + cartridgeLabel : "Erase " + cartridgeLabel + (continuingArchive ? " and continue archive" : " and start backup")
        : readbackMedia ? "Load the required tape" : "Load a prepared scratch tape";
    }
  }

  async function submitBackupMedia(form) {
    const runId = form.dataset.runId;
    const volumeSequence = Number(form.dataset.volumeSequence || 1);
    const mediaPhase = String(form.dataset.mediaPhase || "backup_write");
    const readbackMedia = mediaPhase === "full_readback";
    const continuingArchive = !readbackMedia && volumeSequence > 1;
    const token = state.backupReadinessModalToken;
    const values = new FormData(form);
    const cartridge = form.querySelector('[name="cartridge_id"]');
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#backup-media-error");
    let assignmentAttempted = false;
    if (!values.get("drive_id") || !values.get("cartridge_id")) {
      errorBox.textContent = readbackMedia ? "Load the exact archive tape requested for readback." : "Choose the scratch tape loaded in the drive.";
      errorBox.hidden = false;
      return;
    }
    submit.disabled = true;
    submit.textContent = "Rechecking tape…";
    errorBox.hidden = true;
    try {
      const driveId = String(values.get("drive_id") || "");
      const cartridgeId = String(values.get("cartridge_id") || "");
      const readiness = await loadBackupMediaReadiness("run", runId);
      if (!backupModalSubmissionCurrent(form, token)) return;
      const currentMediaRequest = objectValue(readiness, "media_request");
      const currentPhase = String(pick(currentMediaRequest, "phase") || "backup_write").toLowerCase();
      const currentSequence = Number(pick(currentMediaRequest, "volume_order", "volume_sequence", "media_sequence") || 1);
      if (currentPhase !== mediaPhase || currentSequence !== volumeSequence) throw new Error("The requested tape changed while this form was open. Review the current media request before continuing.");
      const candidate = readiness.candidates.find((item) => String(pick(item, "drive_id")) === driveId && String(pick(item, "cartridge_id")) === cartridgeId);
      if (!candidate) throw new Error(backupServerReadinessMessage(readiness));
      const exactLabel = String(pick(candidate, "cartridge_label") || "");
      const expectedConfirmation = String(pick(candidate, "required_confirmation") || "");
      if (!expectedConfirmation || !exactLabel) throw new Error(readbackMedia ? "The readback request changed. Review the exact tape currently requested." : "The tape selection changed. Review the current eligible tape.");
      submit.textContent = readbackMedia ? "Continuing readback…" : continuingArchive ? "Continuing archive…" : "Starting backup…";
      assignmentAttempted = true;
      await request(endpoints.backupRuns + "/" + encodeURIComponent(runId) + "/media", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          drive_id: driveId,
          expected_stable_id: String(pick(candidate, "stable_id") || ""),
          cartridge_id: cartridgeId,
          volume_sequence: volumeSequence,
          typed_cartridge_label: exactLabel,
          loaded_media_confirmed: true,
          destructive_overwrite_confirmed: !readbackMedia,
          encryption_deviation_confirmed: !readbackMedia,
          confirmation: expectedConfirmation
        })
      });
      await Promise.all([loadOne("backupRuns"), loadOne("jobs"), loadOne("drives"), loadOne("media")]);
      await loadBackupRunDetail(runId, true);
      const continueGuided = backupModalSubmissionCurrent(form, token);
      state.pendingBackupSetup = null;
      updateChrome();
      if (continueGuided) {
        closeModal();
        const target = "#jobs/" + encodeURIComponent(runId);
        if (location.hash !== target) location.hash = target;
        else render();
      } else {
        render();
      }
      scheduleBackupRunPoll();
      toast(continueGuided ? (readbackMedia ? "Readback tape accepted" : continuingArchive ? "Archive continued" : "Backup started") : (readbackMedia ? "Readback tape accepted in background" : continuingArchive ? "Archive continued in background" : "Backup started in background"), readbackMedia ? "TapeScale will read the on-tape ID again before reading backup data." : continuingArchive ? "TapeScale is writing the next ordered archive volume and will request another tape only if needed." : "TapeScale is scanning the snapshot and will verify every tape in the archive after writing it.");
    } catch (error) {
      if (!backupModalSubmissionCurrent(form, token)) {
        if (assignmentAttempted) toast("Backup start needs review", errorMessage(error));
        return;
      }
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      const candidate = backupReadinessCandidates(form.dataset.readinessKey).find((item) => String(pick(item, "drive_id")) === String(form.elements.drive_id && form.elements.drive_id.value || "") && String(pick(item, "cartridge_id")) === String(form.elements.cartridge_id && form.elements.cartridge_id.value || ""));
      const selectedLabel = String(pick(candidate, "cartridge_label") || "tape");
      submit.textContent = readbackMedia ? "Read detected tape " + selectedLabel : "Erase " + selectedLabel + (continuingArchive ? " and continue archive" : " and start backup");
    }
  }

  async function prepareBackupTape(button) {
    const pending = {
      profileId: String(button.dataset.profileId || ""),
      runId: String(button.dataset.runId || ""),
      driveId: String(button.dataset.driveId || ""),
      cartridgeId: String(button.dataset.mediaId || "")
    };
    state.pendingBackupSetup = null;
    if (await refreshTapeInitialization(button)) state.pendingBackupSetup = pending;
  }

  async function refreshBackupReadiness(button) {
    const token = state.backupReadinessModalToken;
    button.disabled = true;
    button.textContent = "Checking…";
    await Promise.all([loadOne("drives"), loadOne("media"), loadOne("qualificationRuns")]);
    if (modalLayer.hidden || token !== state.backupReadinessModalToken) return;
    const runId = String(button.dataset.runId || "");
    const profileId = String(button.dataset.profileId || "");
    if (runId) openAssignBackupMedia(runId);
    else if (profileId) openStartBackup(profileId);
  }

  async function resumePendingBackupSetupIfReady() {
    const pending = state.pendingBackupSetup;
    if (!pending) return false;
    let readiness;
    try {
      readiness = await loadBackupMediaReadiness(pending.runId ? "run" : "profile", pending.runId || pending.profileId);
    } catch (_) {
      return false;
    }
    if (state.pendingBackupSetup !== pending || !readiness.candidates.some((candidate) =>
      String(candidate.drive_id) === pending.driveId && String(candidate.cartridge_id) === pending.cartridgeId)) return false;
    state.pendingBackupSetup = null;
    const target = pending.runId ? "#jobs/" + encodeURIComponent(pending.runId) : "#jobs";
    const reopen = () => {
      const pair = { driveId: pending.driveId, cartridgeId: pending.cartridgeId };
      if (pending.runId) openAssignBackupMedia(pending.runId, pair);
      else if (pending.profileId) openStartBackup(pending.profileId, pair);
      toast("Tape is ready", "Continue the backup with the prepared drive and tape.");
    };
    if (location.hash !== target) {
      window.addEventListener("hashchange", reopen, { once: true });
      location.hash = target;
    } else {
      reopen();
    }
    return true;
  }

  function openCancelBackupRun(runId) {
    const run = orderedBackupRuns().find((item) => recordId(item) === runId);
    if (!run || !backupRunActive(run)) return;
    const body = '<form id="cancel-backup-form" data-run-id="' + esc(runId) + '"><div class="backup-boundary warning"><span aria-hidden="true">×</span><div><strong>Request safe cancellation</strong><p>TapeScale will preserve previous valid backups, retain honest partial-write evidence, and perform required tape cleanup. Cancellation may wait for a safe engine boundary.</p></div></div><div class="form-grid"><div class="form-field full"><label for="backup-cancel-reason">Reason</label><textarea class="textarea" id="backup-cancel-reason" name="reason" maxlength="1000" required placeholder="Why this backup should stop"></textarea></div><div class="form-field full"><label for="backup-cancel-operator">Operator</label><input class="input" id="backup-cancel-operator" name="requested_by_label" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="backup-cancel-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Keep running</button><button class="button button-danger" type="submit">Request cancellation</button></div></form>';
    openModal("Cancel backup run", body);
    document.querySelector("#backup-cancel-reason").focus();
  }

  async function submitCancelBackup(form) {
    const runId = form.dataset.runId;
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#backup-cancel-error");
    submit.disabled = true;
    submit.textContent = "Requesting…";
    errorBox.hidden = true;
    try {
      await request(endpoints.backupRuns + "/" + encodeURIComponent(runId) + "/cancel", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          reason: String(values.get("reason") || "").trim(),
          requested_by_label: String(values.get("requested_by_label") || "").trim(),
          actor_label: String(values.get("requested_by_label") || "").trim()
        })
      });
      closeModal();
      await loadOne("backupRuns");
      await loadBackupRunDetail(runId, true);
      updateChrome();
      render();
      scheduleBackupRunPoll();
      toast("Cancellation requested", "The durable run record will show the safe terminal result.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Request cancellation";
    }
  }

  async function releaseSpool(button) {
    const id = button.dataset.id;
    if (!window.confirm("Permanently remove this attempt’s temporary archive packs from the spool? Keep them if you need to investigate or salvage this backup. The source, tapes, recovery points and job history will stay intact.")) return;
    button.disabled = true;
    try {
      await request(endpoints.backupRuns + "/" + encodeURIComponent(id) + "/release-spool", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ confirm_release: true, actor_label: "Web operator" })
      });
      await loadBackupRunDetail(id, true);
      scheduleBackupRunPoll();
    } catch (error) {
      button.disabled = false;
      toast("Could not queue spool cleanup", errorMessage(error));
    }
  }

  function openDeleteBackupRun(runId) {
    const run = orderedBackupRuns().find((item) => recordId(item) === runId);
    const allowedActions = objectValue(run, "allowed_actions");
    if (!run || pick(allowedActions, "delete") !== true) return;
    const body = '<form id="delete-backup-form" data-run-id="' + esc(runId) + '"><div class="backup-boundary warning"><span aria-hidden="true">×</span><div><strong>Delete this job from Backup Center?</strong><p>This removes the terminal attempt from job history. It does not erase tape data, delete a recovery point, release protected cartridges, or remove retained audit evidence.</p></div></div><dl class="vault-facts"><dt>Backup</dt><dd>' + esc(backupRunProfileName(run)) + '</dd><dt>Status</dt><dd>' + esc(backupRunStateLabel(run)) + '</dd><dt>Request ID</dt><dd class="mono">' + esc(runId) + '</dd></dl><p class="notice danger" id="backup-delete-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Keep job</button><button class="button button-danger" type="submit">Delete job</button></div></form>';
    openModal("Delete job", body);
    document.querySelector('#delete-backup-form [type="submit"]').focus();
  }

  async function submitDeleteBackup(form) {
    const runId = form.dataset.runId;
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#backup-delete-error");
    submit.disabled = true;
    submit.textContent = "Deleting…";
    errorBox.hidden = true;
    try {
      await request(endpoints.backupRuns + "/" + encodeURIComponent(runId), {
        method: "DELETE",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ actor_label: "Web operator" })
      });
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Delete job";
      return;
    }
    state.deletedBackupRunIds.add(runId);
    state.data.backupRuns = state.data.backupRuns.filter((item) => recordId(item) !== runId);
    delete state.data.backupRunDetails[runId];
    delete state.data.backupMediaReadiness[runId];
    delete state.errors["backupRun:" + runId];
    if (state.selectedBackupRunId === runId) state.selectedBackupRunId = null;
    closeModal();
    if (location.hash !== "#jobs") location.hash = "#jobs";
    await Promise.allSettled(["backupRuns", "jobs", "overview"].map(loadOne));
    updateChrome();
    render();
    scheduleBackupRunPoll();
    toast("Job deleted", "Tape and recovery evidence remain retained.");
  }

  function captureBackupRouteUiState() {
    if (!["jobs", "overview"].includes(state.route)) return null;
    const technical = main.querySelector(".backup-technical");
    const phases = main.querySelector(".backup-phase-mobile");
    const focused = main.contains(document.activeElement) ? document.activeElement : null;
    return {
      technicalOpen: Boolean(technical && technical.open),
      phasesOpen: Boolean(phases && phases.open),
      focusId: focused && focused.id || "",
      focusAction: focused && focused.dataset ? focused.dataset.action || "" : "",
      focusRecordId: focused && focused.dataset ? focused.dataset.id || "" : "",
      focusTechnical: Boolean(focused && focused.matches(".backup-technical > summary")),
      selectionStart: focused && typeof focused.selectionStart === "number" ? focused.selectionStart : null,
      selectionEnd: focused && typeof focused.selectionEnd === "number" ? focused.selectionEnd : null,
      scrollX: window.scrollX,
      scrollY: window.scrollY
    };
  }

  function restoreBackupRouteUiState(snapshot) {
    if (!snapshot) return;
    const technical = main.querySelector(".backup-technical");
    const phases = main.querySelector(".backup-phase-mobile");
    if (technical) technical.open = snapshot.technicalOpen;
    if (phases) phases.open = snapshot.phasesOpen;
    let target = snapshot.focusId ? document.getElementById(snapshot.focusId) : null;
    if (!target && snapshot.focusTechnical && technical) target = technical.querySelector("summary");
    if (!target && snapshot.focusAction) {
      target = Array.from(main.querySelectorAll("[data-action]")).find((candidate) => candidate.dataset.action === snapshot.focusAction && (!snapshot.focusRecordId || candidate.dataset.id === snapshot.focusRecordId));
    }
    if (target && typeof target.focus === "function") {
      target.focus({ preventScroll: true });
      if (snapshot.selectionStart !== null && typeof target.setSelectionRange === "function") target.setSelectionRange(snapshot.selectionStart, snapshot.selectionEnd);
    }
    window.scrollTo(snapshot.scrollX, snapshot.scrollY);
  }

  function scheduleBackupRunPoll() {
    if (state.backupRunPollTimer) window.clearTimeout(state.backupRunPollTimer);
    const active = orderedBackupRuns().filter(backupRunActive);
    const selected = state.route === "jobs" ? selectedBackupRun() : null;
    if (selected && backupRunActive(selected) && !active.some((run) => recordId(run) === recordId(selected))) active.push(selected);
    const releasing = selected && state.data.backupRunDetails[recordId(selected)]?.spool_release?.state === "queued";
    if (!active.length && !releasing) {
      state.backupRunPollTimer = null;
      return;
    }
    state.backupRunPollTimer = window.setTimeout(async () => {
      const previouslyActive = new Set(active.map(recordId));
      await loadOne("backupRuns");
      const currentActive = orderedBackupRuns().filter(backupRunActive);
      if (currentActive.some(backupWaitingForOperator)) await Promise.all([loadOne("drives"), loadOne("media")]);
      const selected = state.route === "jobs" ? selectedBackupRun() : null;
      if (selected && (backupRunActive(selected) || releasing)) await loadBackupRunDetail(recordId(selected), true, false);
      const completed = state.data.backupRuns.find((run) => previouslyActive.has(recordId(run)) && !backupRunActive(run));
      if (completed) {
        await Promise.all([loadOne("overview"), loadOne("recoveryPoints")]);
        toast("Backup " + human(backupRunState(completed)), backupFailureDetail(completed) || "The durable result and retained evidence are ready.");
      }
      const routeUi = captureBackupRouteUiState();
      updateChrome();
      if (["jobs", "overview"].includes(state.route)) {
        render();
        restoreBackupRouteUiState(routeUi);
      }
      scheduleBackupRunPoll();
    }, 3500);
  }

  function openAddMedia() {
    const options = ['<option value="">Select a generation</option>'];
    for (let generation = 1; generation <= 10; generation += 1) options.push('<option value="' + generation + '">LTO-' + generation + "</option>");
    const body = '<form id="add-media-form"><div class="form-grid"><div class="form-field full"><label for="media-label">Internal label</label><input class="input" id="media-label" name="internal_label" required pattern="[-A-Za-z0-9._:]+"><small>Letters, numbers, hyphen, underscore, period, and colon.</small></div><div class="form-field"><label for="media-barcode">Barcode</label><input class="input" id="media-barcode" name="barcode"></div><div class="form-field"><label for="media-generation">Media generation</label><select class="select" id="media-generation" name="media_generation" required>' + options.join("") + '</select></div><div class="form-field full"><label for="media-format">Media format</label><input class="input" id="media-format" name="media_format"><small>Optional. TapeScale defaults this from the generation.</small></div><div class="form-field full"><label class="check-option"><input type="checkbox" name="worm"> WORM cartridge</label><small>Mark this cartridge as write-once media.</small></div></div><p class="notice danger" id="media-form-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Add cartridge</button></div></form>';
    openModal("Add cartridge", body);
    document.querySelector("#media-label").focus();
  }

  async function submitMedia(form) {
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-form-error");
    submit.disabled = true;
    submit.textContent = "Adding…";
    errorBox.hidden = true;
    const values = new FormData(form);
    const payload = {
      internal_label: String(values.get("internal_label") || "").trim(),
      barcode: String(values.get("barcode") || "").trim() || null,
      media_generation: Number(values.get("media_generation")),
      media_format: String(values.get("media_format") || "").trim() || null,
      worm: values.get("worm") === "on"
    };
    try {
      const response = await request(endpoints.media, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify(payload)
      });
      const created = response && (response.media || response);
      if (created && typeof created === "object") state.data.media = [created].concat(state.data.media.filter((item) => recordId(item) !== recordId(created)));
      closeModal();
      await loadOne("media");
      updateChrome();
      render();
      toast("Cartridge added", "Inventory was refreshed from TapeScale.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Add cartridge";
    }
  }

  function mediaSummaryById(id) {
    return state.data.media.find((item) => recordId(item) === id || String(mediaName(item)) === id) || null;
  }

  function currentMediaStateVersion(id) {
    const summary = mediaSummaryById(id) || {};
    const detail = mediaDetail(id) || {};
    const cartridge = Object.assign({}, summary, objectValue(detail, "cartridge"));
    return Number(pick(cartridge, "state_version") || 0);
  }

  async function refreshMediaRecord(id) {
    invalidateMediaReuseEvaluations(id);
    await Promise.all([loadOne("media"), loadOne("mediaPools")]);
    await loadMediaDetail(id, true);
    updateChrome();
    render();
  }

  function openMediaPoolForm() {
    const body = '<form id="media-pool-form"><div class="media-modal-boundary"><span aria-hidden="true">P</span><div><strong>Create an administrative retention pool</strong><p>Pool creation groups cartridges by purpose. It does not write to or otherwise modify physical media.</p></div></div><div class="form-grid"><div class="form-field full"><label for="media-pool-name">Pool name</label><input class="input" id="media-pool-name" name="name" maxlength="128" required placeholder="Monthly archive"></div><div class="form-field"><label for="media-pool-purpose">Purpose</label><select class="select" id="media-pool-purpose" name="purpose" required><option value="routine">Routine protection</option><option value="archive">Archive</option><option value="scratch">Scratch / reuse candidates</option><option value="cleaning">Cleaning cartridges</option></select></div><div class="form-field"><label class="check-option media-check"><input type="checkbox" name="indefinite_retention"> Indefinite retention</label><small>Use when cartridges remain protected without a scheduled expiry.</small></div><div class="form-field full"><label for="media-pool-description">Description</label><textarea class="textarea" id="media-pool-description" name="description" maxlength="1000" placeholder="Optional handling and retention context"></textarea></div><div class="form-field full"><label for="media-pool-actor">Operator</label><input class="input" id="media-pool-actor" name="actor" maxlength="128" value="Web operator" required></div></div><p class="notice danger" id="media-pool-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Create pool</button></div></form>';
    openModal("Create retention pool", body);
    document.querySelector("#media-pool-name").focus();
  }

  async function submitMediaPool(form) {
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-pool-error");
    submit.disabled = true;
    submit.textContent = "Creating…";
    errorBox.hidden = true;
    try {
      await request(endpoints.mediaPools, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          name: String(values.get("name") || "").trim(),
          purpose: String(values.get("purpose") || "routine"),
          indefinite_retention: values.get("indefinite_retention") === "on",
          details: { description: String(values.get("description") || "").trim() || null },
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await loadOne("mediaPools");
      render();
      toast("Retention pool created", "The pool is ready for explicit cartridge assignment.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Create pool";
    }
  }

  function openMediaPoolAssignment(id) {
    const summary = mediaSummaryById(id);
    if (!summary) return;
    const currentPoolId = mediaPoolId(summary);
    const version = currentMediaStateVersion(id);
    const options = ['<option value=""' + (currentPoolId === "unassigned" ? " selected" : "") + '>Unassigned</option>'].concat(state.data.mediaPools.map((pool) => '<option value="' + esc(recordId(pool)) + '"' + (recordId(pool) === currentPoolId ? " selected" : "") + '>' + esc(label(pick(pool, "name"))) + " · " + esc(human(pick(pool, "purpose") || "routine")) + "</option>"));
    const body = '<form id="media-pool-assignment-form" data-media-id="' + esc(id) + '"><div class="media-modal-boundary"><span aria-hidden="true">↦</span><div><strong>Administrative assignment only</strong><p>Changing the pool updates retention metadata for ' + esc(label(mediaName(summary))) + '. Physical tape content is unchanged.</p></div></div><div class="form-grid"><div class="form-field full"><label for="media-assignment-pool">Destination pool</label><select class="select" id="media-assignment-pool" name="pool_id">' + options.join("") + '</select></div><div class="form-field"><label for="media-assignment-actor">Operator</label><input class="input" id="media-assignment-actor" name="actor" maxlength="128" value="Web operator" required></div><div class="form-field"><label>Expected record state</label><input class="input input-mono" value="v' + version + '" disabled><input type="hidden" name="expected_state_version" value="' + version + '"></div><div class="form-field full"><small>TapeScale rejects this request if another operator changed the cartridge after this dossier was loaded.</small></div></div><input type="hidden" name="idempotency_key" value="' + esc(operationKey("pool-assignment")) + '"><p class="notice danger" id="media-assignment-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Save assignment</button></div></form>';
    openModal("Assign " + mediaName(summary) + " to a pool", body);
    document.querySelector("#media-assignment-pool").focus();
  }

  async function submitMediaPoolAssignment(form) {
    const id = form.dataset.mediaId;
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-assignment-error");
    submit.disabled = true;
    submit.textContent = "Saving…";
    errorBox.hidden = true;
    try {
      await request(endpoints.media + "/" + encodeURIComponent(id) + "/pool-assignment", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          pool_id: String(values.get("pool_id") || "") || null,
          expected_state_version: Number(values.get("expected_state_version")),
          idempotency_key: String(values.get("idempotency_key")),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await refreshMediaRecord(id);
      toast("Pool assignment saved", "The cartridge dossier now reflects the current retention pool.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Save assignment";
    }
  }

  function updateMediaHoldExpiry(form) {
    if (!form) return;
    const kind = form.querySelector('[name="kind"]');
    const expiry = form.querySelector('[name="expires_at"]');
    if (!kind || !expiry) return;
    const manual = kind.value === "manual";
    if (!manual) expiry.value = "";
    expiry.disabled = !manual;
    const help = expiry.nextElementSibling;
    if (help) {
      help.id = "media-hold-expiry-help";
      help.textContent = manual
        ? "Only manual holds can auto-expire. Leave blank to require an explicit release."
        : human(kind.value) + " holds cannot auto-expire and require an explicit release.";
      expiry.setAttribute("aria-describedby", help.id);
    }
  }

  function openMediaHoldForm(id) {
    const summary = mediaSummaryById(id);
    if (!summary) return;
    const version = currentMediaStateVersion(id);
    const body = '<form id="media-hold-form" data-media-id="' + esc(id) + '"><div class="media-modal-boundary warning"><span aria-hidden="true">!</span><div><strong>Hold ' + esc(label(mediaName(summary))) + ' against reuse</strong><p>Manual, legal, and archive holds remain visible in the cartridge dossier and are evaluated before any future write workflow.</p></div></div><div class="form-grid"><div class="form-field"><label for="media-hold-kind">Hold type</label><select class="select" id="media-hold-kind" name="kind" required><option value="manual">Manual</option><option value="legal">Legal</option><option value="archive">Archive</option></select></div><div class="form-field"><label for="media-hold-expiry">Expires at</label><input class="input" id="media-hold-expiry" name="expires_at" type="datetime-local"><small>Only manual holds can auto-expire. Leave blank to require an explicit release.</small></div><div class="form-field full"><label for="media-hold-reason">Reason</label><textarea class="textarea" id="media-hold-reason" name="reason" maxlength="1000" required placeholder="Why this cartridge must remain protected"></textarea></div><div class="form-field"><label for="media-hold-actor">Operator</label><input class="input" id="media-hold-actor" name="actor" maxlength="128" value="Web operator" required></div><div class="form-field"><label>Expected record state</label><input class="input input-mono" value="v' + version + '" disabled><input type="hidden" name="expected_state_version" value="' + version + '"></div></div><input type="hidden" name="idempotency_key" value="' + esc(operationKey("media-hold")) + '"><p class="notice danger" id="media-hold-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Add hold</button></div></form>';
    openModal("Add cartridge hold", body);
    updateMediaHoldExpiry(document.querySelector("#media-hold-form"));
    document.querySelector("#media-hold-kind").focus();
  }

  async function submitMediaHold(form) {
    const id = form.dataset.mediaId;
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-hold-error");
    submit.disabled = true;
    submit.textContent = "Recording…";
    errorBox.hidden = true;
    const expires = String(values.get("expires_at") || "");
    const kind = String(values.get("kind"));
    try {
      await request(endpoints.media + "/" + encodeURIComponent(id) + "/holds", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          kind,
          reason: String(values.get("reason") || "").trim(),
          expires_at: kind === "manual" && expires ? new Date(expires).toISOString() : null,
          expected_state_version: Number(values.get("expected_state_version")),
          idempotency_key: String(values.get("idempotency_key")),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await refreshMediaRecord(id);
      toast("Cartridge hold added", "The hold now participates in every reuse evaluation.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Add hold";
    }
  }

  function openMediaHoldRelease(mediaId, holdId) {
    const summary = mediaSummaryById(mediaId);
    if (!summary || !holdId) return;
    const version = currentMediaStateVersion(mediaId);
    const body = '<form id="media-hold-release-form" data-media-id="' + esc(mediaId) + '" data-hold-id="' + esc(holdId) + '"><div class="media-modal-boundary warning"><span aria-hidden="true">!</span><div><strong>Release a recorded hold</strong><p>This removes one retention blocker from ' + esc(label(mediaName(summary))) + '. Other holds and recovery dependencies remain in force.</p></div></div><div class="form-grid"><div class="form-field full"><label for="media-release-reason">Release reason</label><textarea class="textarea" id="media-release-reason" name="reason" maxlength="1000" required placeholder="Document the authority and reason for this release"></textarea></div><div class="form-field"><label for="media-release-actor">Operator</label><input class="input" id="media-release-actor" name="actor" maxlength="128" value="Web operator" required></div><div class="form-field"><label>Expected record state</label><input class="input input-mono" value="v' + version + '" disabled><input type="hidden" name="expected_state_version" value="' + version + '"></div></div><input type="hidden" name="idempotency_key" value="' + esc(operationKey("hold-release")) + '"><p class="notice danger" id="media-release-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit">Release hold</button></div></form>';
    openModal("Release cartridge hold", body);
    document.querySelector("#media-release-reason").focus();
  }

  async function submitMediaHoldRelease(form) {
    const mediaId = form.dataset.mediaId;
    const holdId = form.dataset.holdId;
    const values = new FormData(form);
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-release-error");
    submit.disabled = true;
    submit.textContent = "Releasing…";
    errorBox.hidden = true;
    try {
      await request("/holds/" + encodeURIComponent(holdId) + "/release", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          reason: String(values.get("reason") || "").trim(),
          expected_state_version: Number(values.get("expected_state_version")),
          idempotency_key: String(values.get("idempotency_key")),
          actor: String(values.get("actor") || "").trim() || null
        })
      });
      closeModal();
      await refreshMediaRecord(mediaId);
      toast("Cartridge hold released", "The release is retained in the cartridge history.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Release hold";
    }
  }

  function openMediaReuseEvaluation(id) {
    const summary = mediaSummaryById(id);
    if (!summary) return;
    const drives = state.data.drives;
    const options = drives.map((drive) => {
      const driveId = recordId(drive);
      const selected = state.mediaReuseDriveByMedia[id] === driveId;
      return '<option value="' + esc(driveId) + '"' + (selected ? " selected" : "") + '>' + esc(label(pick(drive, "vendor"))) + " " + esc(label(pick(drive, "model"))) + " · " + esc(label(pick(drive, "stable_id", "name", "device"))) + "</option>";
    });
    const body = '<form id="media-reuse-form" data-media-id="' + esc(id) + '"><div class="media-modal-boundary"><span aria-hidden="true">✓</span><div><strong>Read-only decision support</strong><p>TapeScale will evaluate ' + esc(label(mediaName(summary))) + ' against one exact drive, current holds, retained recovery points, content, and physical compatibility. No media mutation is available here.</p></div></div><div class="form-grid"><div class="form-field full"><label for="media-reuse-drive">Exact physical drive</label><select class="select" id="media-reuse-drive" name="drive_id" required><option value="">Select a drive</option>' + options.join("") + '</select><small>The drive UUID is sent with the evaluation and the stable hardware identity is shown for operator confirmation.</small></div></div>' + (drives.length ? "" : '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>No drives are available</strong><span>Connect and reconcile a SAS tape drive before requesting a compatibility decision.</span></div></div>') + '<p class="notice danger" id="media-reuse-error" hidden></p><div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-primary" type="submit"' + (drives.length ? "" : " disabled") + '>Run evaluation</button></div></form>';
    openModal("Evaluate cartridge reuse", body);
    document.querySelector("#media-reuse-drive").focus();
  }

  async function submitMediaReuseEvaluation(form) {
    const id = form.dataset.mediaId;
    const values = new FormData(form);
    const driveId = String(values.get("drive_id") || "");
    if (!id || !driveId) return;
    const key = id + ":" + driveId;
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#media-reuse-error");
    submit.disabled = true;
    submit.textContent = "Evaluating…";
    errorBox.hidden = true;
    state.mediaReuseDriveByMedia[id] = driveId;
    state.mediaReuseLoading.add(key);
    delete state.data.mediaReuseEvaluations[key];
    delete state.mediaReuseEvaluatedAt[key];
    try {
      const payload = await request(endpoints.media + "/" + encodeURIComponent(id) + "/reuse-evaluation?drive_id=" + encodeURIComponent(driveId));
      state.data.mediaReuseEvaluations[key] = payload && typeof payload === "object" ? payload : {};
      const evaluatedAt = Date.now();
      state.mediaReuseEvaluatedAt[key] = evaluatedAt;
      window.setTimeout(() => {
        if (state.mediaReuseEvaluatedAt[key] === evaluatedAt && state.route === "tapes" && recordId(selectedMedia()) === id) render();
      }, 90050);
      state.mediaReuseLoading.delete(key);
      closeModal();
      render();
      const evaluation = payload && (payload.evaluation || payload);
      toast(pick(evaluation, "allowed", "eligible") === true ? "Reuse evaluation passed" : "Reuse evaluation found blockers", "The exact-drive decision and affected recovery points are shown in the dossier.");
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      submit.disabled = false;
      submit.textContent = "Run evaluation";
    } finally {
      state.mediaReuseLoading.delete(key);
    }
  }

  function qualificationMedia() {
    return state.data.media.filter((item) => item.worm !== true && count(pick(item, "active_holds")) === 0 && pick(item, "has_content") !== true && !pick(item, "reserved_by") && !["foreign", "mismatch"].includes(String(pick(item, "identity_status") || "")));
  }

  function newQualificationIdempotencyKey() {
    if (!window.crypto || typeof window.crypto.getRandomValues !== "function") throw new Error("This browser cannot create a safe qualification request identity.");
    if (typeof window.crypto.randomUUID === "function") return window.crypto.randomUUID();
    const bytes = new Uint8Array(16);
    window.crypto.getRandomValues(bytes);
    bytes[6] = (bytes[6] & 15) | 64;
    bytes[8] = (bytes[8] & 63) | 128;
    const hex = Array.from(bytes, (value) => value.toString(16).padStart(2, "0")).join("");
    return hex.slice(0, 8) + "-" + hex.slice(8, 12) + "-" + hex.slice(12, 16) + "-" + hex.slice(16, 20) + "-" + hex.slice(20);
  }

  function tapeInitializePendingKey(driveId, cartridgeId) {
    return "tapescale.qualification-request.v1." + driveId + "." + cartridgeId;
  }

  function tapeInitializeIdempotencyKey(form, driveId, stableId, cartridgeId, cartridgeLabel) {
    const storageKey = tapeInitializePendingKey(driveId, cartridgeId);
    const requestScope = driveId + "\n" + stableId + "\n" + cartridgeId + "\n" + cartridgeLabel;
    if (form && form.dataset.idempotencyScope === requestScope && form.dataset.idempotencyKey) return form.dataset.idempotencyKey;
    try {
      const retained = JSON.parse(window.localStorage.getItem(storageKey) || "null");
      if (retained
        && typeof retained.idempotencyKey === "string"
        && retained.stableId === stableId
        && retained.cartridgeLabel === cartridgeLabel) {
        if (form) {
          form.dataset.idempotencyScope = requestScope;
          form.dataset.idempotencyKey = retained.idempotencyKey;
        }
        return retained.idempotencyKey;
      }
    } catch (_) {
      // A corrupt or unavailable browser store must not weaken server checks.
    }
    const idempotencyKey = newQualificationIdempotencyKey();
    try {
      window.localStorage.setItem(storageKey, JSON.stringify({ idempotencyKey, stableId, cartridgeLabel }));
    } catch (_) {
      // The current form still retains the key for same-page retries.
    }
    if (form) {
      form.dataset.idempotencyScope = requestScope;
      form.dataset.idempotencyKey = idempotencyKey;
    }
    return idempotencyKey;
  }

  function clearTapeInitializeIdempotency(form, driveId, cartridgeId) {
    try {
      window.localStorage.removeItem(tapeInitializePendingKey(driveId, cartridgeId));
    } catch (_) {
      // Storage may be disabled; the server remains the authority.
    }
    if (form) {
      delete form.dataset.idempotencyScope;
      delete form.dataset.idempotencyKey;
    }
  }

  function activeQualificationForDrive(driveId) {
    return state.data.qualificationRuns.find((run) => String(pick(run, "drive_id")) === String(driveId) && ["queued", "running"].includes(String(pick(run, "state") || "").toLowerCase())) || null;
  }

  function tapeInitializeMedia(driveId) {
    const loadedId = detectedCartridgeId(state.data.drives.find((drive) => recordId(drive) === driveId));
    const eligible = qualificationMedia().filter((item) => !loadedId || recordId(item) === loadedId);
    const active = activeQualificationForDrive(driveId);
    const activeCartridge = active && state.data.media.find((item) => recordId(item) === String(pick(active, "cartridge_id")));
    if (!activeCartridge || eligible.some((item) => recordId(item) === recordId(activeCartridge))) return eligible;
    return [activeCartridge].concat(eligible);
  }

  function tapeInitializeCartridgeAllowed(item, driveId) {
    if (!item) return false;
    if (tapeInitializeMedia(driveId).some((candidate) => recordId(candidate) === recordId(item))) return true;
    const active = activeQualificationForDrive(driveId);
    return Boolean(active)
      && String(pick(active, "cartridge_id")) === recordId(item)
      && String(pick(active, "expected_cartridge_label", "cartridge_label")) === String(mediaName(item));
  }

  function activeOperationForDrive(driveId) {
    return state.data.driveOperations.find((operation) => String(pick(operation, "drive_id")) === String(driveId) && ["queued", "running"].includes(String(pick(operation, "state") || "").toLowerCase())) || null;
  }

  function loadedTapeGeneration(drive) {
    const health = objectValue(drive, "health");
    const explicit = Number(pick(health, "loaded_media_generation"));
    if (Number.isInteger(explicit) && explicit >= 1 && explicit <= 10) return explicit;
    const match = String(pick(health, "raw_mt_status") || "").toUpperCase().match(/LTO-(10|[1-9])(?![0-9])/);
    return match ? Number(match[1]) : null;
  }

  function tapeInitializeDriveBlocker(drive) {
    if (!drive) return "Select a drive.";
    const health = objectValue(drive, "health");
    const observedAt = new Date(pick(drive, "last_observed_at") || 0).getTime();
    if (!systemFeatureEnabled("tape_preparation_enabled", "lab_tape_qualification_enabled")) return "Destructive tape preparation is disabled in this deployment.";
    if (!Number.isFinite(observedAt) || Date.now() - observedAt > 120000) return "The drive observation is stale; refresh and wait for the worker.";
    if (health.present !== true || health.accessible !== true) return "The configured tape device is not present and accessible.";
    if (health.identity_verified !== true || health.identity_conflict === true) return "The drive lacks one unambiguous stable SCSI identity.";
    if (health.motion_position_uncertain === true) return "A prior result left tape position uncertain; reconcile the drive first.";
    if (health.immediate_mode !== false || health.in_flight !== 0) return "Kernel tape I/O state is not safe for qualification.";
    if (health.medium_loaded !== true || health.ready !== true) return "Load the designated scratch cartridge and wait for the drive to report ready.";
    if (!loadedTapeGeneration(drive)) return "The loaded tape did not report a recognizable LTO generation; TapeScale will not guess its capacity.";
    if (!["unlabeled", "known"].includes(health.loaded_tape_identity_status)) return "Wait for the worker to identify the loaded tape or confirm that it is blank. Refresh the drive before preparing it.";
    if (health.loaded_tape_identity_status === "known" && !detectedCartridgeId(drive)) return "The drive has not verified the loaded cartridge ID.";
    if (detectedCartridgeId(drive) && !tapeInitializeMedia(recordId(drive)).length) return "The loaded tape is protected, reserved or unavailable for preparation. Load an eligible scratch tape.";
    if (activeOperationForDrive(recordId(drive))) return "A tape motion request is already active on this drive.";
    return null;
  }

  function exactQualificationRun(driveId, cartridgeId, cartridgeLabel) {
    const drive = state.data.drives.find((item) => recordId(item) === String(driveId));
    const cartridge = state.data.media.find((item) => recordId(item) === String(cartridgeId));
    return state.data.qualificationRuns
      .filter((run) => String(pick(run, "drive_id")) === String(driveId) && String(pick(run, "cartridge_id")) === String(cartridgeId) && String(pick(run, "expected_cartridge_label", "cartridge_label")) === String(cartridgeLabel))
      .sort((left, right) => new Date(pick(right, "created_at", "started_at") || 0) - new Date(pick(left, "created_at", "started_at") || 0))
      .find((run) => {
        const runState = String(pick(run, "state") || "").toLowerCase();
        if (["queued", "running"].includes(runState)) return true;
        return runState === "passed" && Boolean(drive) && Boolean(cartridge) && recoveryQualificationMatches(run, drive, cartridge);
      }) || null;
  }

  function tapeInitializeDriveOptions(initialDriveId) {
    return ['<option value="">Select the loaded tape drive</option>'].concat(state.data.drives.map((drive) => {
      const blocker = tapeInitializeDriveBlocker(drive);
      const active = activeQualificationForDrive(recordId(drive));
      const selected = String(recordId(drive)) === String(initialDriveId) ? " selected" : "";
      const unavailable = blocker && !active ? " disabled" : "";
      const suffix = active ? " · qualification " + human(pick(active, "state")) : blocker ? " · " + blocker : drive.reconciled === true ? " · ready" : " · identity trust required";
      return '<option value="' + esc(recordId(drive)) + '"' + selected + unavailable + '>' + esc(label(pick(drive, "model", "stable_id", "observed_path"))) + " · " + esc(label(pick(drive, "observed_path"))) + esc(suffix) + "</option>";
    }));
  }

  function tapeInitializeMediaOptions(initialMediaId, driveId) {
    const active = activeQualificationForDrive(driveId);
    return ['<option value="">Choose the blank or legacy tape record once</option>'].concat(tapeInitializeMedia(driveId).map((item) => {
      const resume = active && String(pick(active, "cartridge_id")) === recordId(item);
      return '<option value="' + esc(recordId(item)) + '" data-label="' + esc(mediaName(item)) + '"' + (String(recordId(item)) === String(initialMediaId) ? " selected" : "") + '>' + esc(mediaName(item)) + (pick(item, "barcode") ? " · " + esc(pick(item, "barcode")) : "") + " · " + esc(label(pick(item, "media_format", "media_generation"))) + (resume ? " · resume " + esc(human(pick(active, "state"))) : "") + "</option>";
    }));
  }

  async function refreshTapeInitialization(button) {
    const token = ++state.backupReadinessModalToken;
    openModal("Prepare tape", '<div class="source-browser-loading" role="status">Checking the loaded cartridge…</div>');
    const keys = ["drives", "media", "qualificationRuns"];
    await Promise.all(keys.map(loadOne));
    if (token !== state.backupReadinessModalToken || modalLayer.hidden) return false;
    if (keys.some((key) => state.errors[key])) {
      openModal("Prepare tape", '<p role="alert">TapeScale could not refresh the drive, inventory and preparation records. Close this window and try again.</p>');
      return false;
    }
    return openTapeInitialization(button);
  }

  function openTapeInitialization(button) {
    if (!systemFeatureEnabled("tape_preparation_enabled", "lab_tape_qualification_enabled")) {
      toast("Tape setup is disabled", "Enable TAPESCALE_TAPE_PREPARATION_ENABLED on both the API and worker first.");
      return false;
    }
    const requestedDriveId = button && button.dataset.driveId;
    const safeDrives = state.data.drives.filter((drive) => !tapeInitializeDriveBlocker(drive) || activeQualificationForDrive(recordId(drive)));
    const initialDriveId = requestedDriveId || (safeDrives.length === 1 ? recordId(safeDrives[0]) : state.data.drives.length === 1 ? recordId(state.data.drives[0]) : "");
    const requestedMediaId = button && button.dataset.mediaId || "";
    const existingMedia = tapeInitializeMedia(initialDriveId);
    const active = activeQualificationForDrive(initialDriveId);
    const activeMediaId = active && String(pick(active, "cartridge_id") || "");
    const initialDrive = state.data.drives.find((drive) => recordId(drive) === String(initialDriveId));
    const detectedId = detectedCartridgeId(initialDrive);
    const initialMediaId = activeMediaId || detectedId || requestedMediaId;
    const initialMode = existingMedia.length ? "existing" : "new";
    const fixedSelection = safeDrives.length === 1 && Boolean(detectedId || activeMediaId);
    const initialMedia = existingMedia.find((item) => recordId(item) === String(initialMediaId));
    const observedGeneration = loadedTapeGeneration(initialDrive);
    const generations = observedGeneration
      ? ['<option value="' + observedGeneration + '" selected>LTO-' + observedGeneration + ' · detected from loaded tape</option>']
      : ['<option value="">Generation unavailable</option>'];
    const driveControl = safeDrives.length === 1 && initialDrive
      ? '<div class="form-field"><label>Drive reporting loaded and ready</label><div class="static-field"><strong>' + esc(label(pick(initialDrive, "model", "stable_id", "observed_path"))) + '</strong><small>' + esc(label(pick(initialDrive, "observed_path", "stable_id"))) + '</small></div><select id="tape-init-drive" name="drive_id" required hidden>' + tapeInitializeDriveOptions(initialDriveId).join("") + '</select></div>'
      : '<div class="form-field"><label for="tape-init-drive">Drive reporting loaded and ready</label><select class="select" id="tape-init-drive" name="drive_id" required>' + tapeInitializeDriveOptions(initialDriveId).join("") + '</select></div>';
    const modeControl = fixedSelection
      ? '<select id="tape-init-media-mode" name="media_mode" hidden><option value="existing" selected>Existing</option></select>'
      : existingMedia.length === 0
        ? '<select id="tape-init-media-mode" name="media_mode" hidden><option value="new" selected>New</option></select>'
        : '<div class="form-field"><label for="tape-init-media-mode">Cartridge record</label><select class="select" id="tape-init-media-mode" name="media_mode"><option value="existing"' + (initialMode === "existing" ? " selected" : "") + '>Use a registered eligible cartridge</option><option value="new"' + (initialMode === "new" ? " selected" : "") + '>Register a new non-WORM cartridge</option></select></div>';
    const existingControl = fixedSelection && initialMedia
      ? '<div class="form-field"><label>Loaded scratch cartridge</label><div class="static-field" data-tape-init-media-fact><strong>' + esc(mediaName(initialMedia)) + '</strong><small>' + esc(label(pick(initialMedia, "media_format", "media_generation"))) + '</small></div><select id="tape-init-cartridge" name="cartridge_id" hidden><option value="' + esc(recordId(initialMedia)) + '" data-label="' + esc(mediaName(initialMedia)) + '" selected>' + esc(mediaName(initialMedia)) + '</option></select></div>'
      : '<div class="form-field"><label for="tape-init-cartridge">Registered scratch cartridge</label><select class="select" id="tape-init-cartridge" name="cartridge_id">' + tapeInitializeMediaOptions(initialMediaId, initialDriveId).join("") + '</select></div>';
    const body = [
      '<form id="tape-initialize-form">',
      '<div class="tape-init-hero"><span aria-hidden="true">!</span><div><small>One destructive action, then automatic identification</small><strong>Prepare the loaded scratch tape</strong><p>TapeScale erases and tests the cartridge, writes a durable internal tape ID, then reads that ID back. The first backup replaces the preparation ID with its permanent archive-volume ID automatically. The final button is the only destructive confirmation.</p></div></div>',
      '<section class="tape-init-section"><div class="tape-init-section-head"><span>1</span><div><strong>Loaded SAS tape drive</strong><small>The exact stable identity is rechecked and automatically reconciled before any tape command.</small></div></div>' + driveControl + '<div class="tape-init-drive-state" id="tape-init-drive-state"></div></section>',
      '<section class="tape-init-section"><div class="tape-init-section-head"><span>2</span><div><strong>Scratch cartridge</strong><small>Choose this once because an unprepared tape has no TapeScale ID to read. Future loads are identified automatically from the tape itself.</small></div></div>' + modeControl + '<div id="tape-init-existing">' + existingControl + '</div><div class="tape-init-new" id="tape-init-new" hidden><div class="form-grid"><div class="form-field full"><label for="tape-init-label">New inventory label</label><input class="input input-mono" id="tape-init-label" name="internal_label" maxlength="128" pattern="[-A-Za-z0-9._:]+" placeholder="SCRATCH001"><small>This is the human name. TapeScale also writes a machine-readable ID to the tape.</small></div><div class="form-field"><label for="tape-init-barcode">Barcode</label><input class="input input-mono" id="tape-init-barcode" name="barcode" maxlength="128" placeholder="Optional"></div><div class="form-field"><label for="tape-init-generation">Media generation</label><select class="select" id="tape-init-generation" name="media_generation">' + generations.join("") + '</select></div></div><div class="tape-init-nonworm"><span aria-hidden="true">✓</span><div><strong>Non-WORM only</strong><small>This workflow always registers the new cartridge with WORM disabled.</small></div></div></div></section>',
      '<section class="tape-init-section destructive"><div class="tape-init-section-head"><span>!</span><div><strong>The selected tape will be erased, identified, and tested</strong><small>Every existing byte on it will be lost. TapeScale writes its ID, reads it back, exercises tape motion and data I/O, and finishes at beginning of tape.</small></div></div></section>',
      '<div class="tape-init-progress" id="tape-init-progress" role="status" aria-live="polite" hidden></div>',
      '<p class="notice danger" id="tape-init-error" hidden></p>',
      '<div class="modal-foot"><button class="button button-quiet" type="button" data-action="close-modal">Cancel</button><button class="button button-danger" type="submit"' + (safeDrives.length ? "" : " disabled") + '>' + (initialMedia ? "Erase " + esc(mediaName(initialMedia)) + " and prepare" : "Erase and prepare tape") + '</button></div>',
      '</form>'
    ].join("");
    openModal("Prepare tape", body);
    const modal = modalLayer.querySelector(".modal");
    if (modal) modal.classList.add("tape-init-modal");
    updateTapeInitializeForm(document.querySelector("#tape-initialize-form"));
    return true;
  }

  function tapeInitializeLabel(form) {
    if (!form) return "";
    const mode = form.elements.media_mode.value;
    if (mode === "new") return String(form.elements.internal_label.value || "").trim();
    const select = form.elements.cartridge_id;
    const option = select && select.options[select.selectedIndex];
    const record = state.data.media.find((item) => recordId(item) === String(select && select.value || ""));
    return String(option && option.dataset.label || record && mediaName(record) || "");
  }

  function resetTapeInitializeAssertions(form) {
    if (!form) return;
    delete form.dataset.idempotencyScope;
    delete form.dataset.idempotencyKey;
  }

  function updateTapeInitializeForm(form) {
    if (!form) return;
    let mode = form.elements.media_mode.value;
    const existing = form.querySelector("#tape-init-existing");
    const fresh = form.querySelector("#tape-init-new");
    const existingSelect = form.elements.cartridge_id;
    const driveId = String(form.elements.drive_id.value || "");
    if (form.dataset.driveId !== undefined && form.dataset.driveId !== driveId) {
      const active = activeQualificationForDrive(driveId);
      const preferred = active ? String(pick(active, "cartridge_id") || "") : detectedCartridgeId(state.data.drives.find((item) => recordId(item) === driveId));
      existingSelect.innerHTML = tapeInitializeMediaOptions(preferred, driveId).join("");
      if (preferred) {
        form.elements.media_mode.value = "existing";
        mode = "existing";
      }
    }
    form.dataset.driveId = driveId;
    const newControls = [form.elements.internal_label, form.elements.barcode, form.elements.media_generation].filter(Boolean);
    existing.hidden = mode !== "existing";
    fresh.hidden = mode !== "new";
    existingSelect.disabled = mode !== "existing";
    existingSelect.required = mode === "existing";
    newControls.forEach((control) => { control.disabled = mode !== "new"; });
    form.elements.internal_label.required = mode === "new";
    form.elements.media_generation.required = mode === "new";
    const drive = state.data.drives.find((item) => recordId(item) === driveId);
    const newChoice = form.elements.media_mode.querySelector('option[value="new"]');
    if (newChoice) newChoice.disabled = Boolean(detectedCartridgeId(drive));
    const observedGeneration = loadedTapeGeneration(drive);
    if (mode === "new" && form.elements.media_generation) {
      form.elements.media_generation.innerHTML = observedGeneration
        ? '<option value="' + observedGeneration + '" selected>LTO-' + observedGeneration + ' · detected from loaded tape</option>'
        : '<option value="">Generation unavailable</option>';
    }
    const driveState = form.querySelector("#tape-init-drive-state");
    const blocker = tapeInitializeDriveBlocker(drive);
    const active = drive && activeQualificationForDrive(recordId(drive));
    const stableId = drive && pick(drive, "stable_id");
    if (driveState) {
      driveState.className = "tape-init-drive-state " + (blocker && !active ? "blocked" : active ? "active" : "ready");
      driveState.innerHTML = drive ? '<span aria-hidden="true">' + (blocker && !active ? "!" : active ? "▶" : "✓") + '</span><div><strong>' + esc(blocker && !active ? blocker : active ? "An exact qualification may already be active" : "Drive is loaded and motion-safe") + '</strong><small>' + esc(label(stableId)) + " · " + esc(label(pick(drive, "observed_path"))) + "</small></div>" : '<span aria-hidden="true">·</span><div><strong>Select a loaded drive</strong><small>No hardware is bound yet.</small></div>';
    }
    const labelText = tapeInitializeLabel(form);
    const selectedRecord = mode === "existing" && state.data.media.find((item) => recordId(item) === String(existingSelect.value || ""));
    const staticMedia = form.querySelector("[data-tape-init-media-fact]");
    if (staticMedia && selectedRecord) {
      const recordedGeneration = Number(pick(selectedRecord, "media_generation", "generation"));
      const generationFact = observedGeneration && Number.isInteger(recordedGeneration) && recordedGeneration !== observedGeneration
        ? "Recorded LTO-" + recordedGeneration + " · loaded tape reports LTO-" + observedGeneration + " · preparation will correct the record"
        : observedGeneration ? "LTO-" + observedGeneration + " · detected from loaded tape" : label(pick(selectedRecord, "media_format", "media_generation"));
      staticMedia.innerHTML = '<strong>' + esc(mediaName(selectedRecord)) + '</strong><small>' + esc(generationFact) + '</small>';
    }
    const submit = form.querySelector('[type="submit"]');
    if (submit) {
      const existingRun = selectedRecord && exactQualificationRun(driveId, recordId(selectedRecord), labelText);
      form.querySelector(".tape-init-section.destructive").hidden = Boolean(existingRun);
      submit.classList.toggle("button-danger", !existingRun);
      submit.classList.toggle("button-primary", Boolean(existingRun));
      submit.disabled = Boolean(blocker && !active) || !labelText || Boolean(active && !existingRun);
      submit.textContent = existingRun ? "View preparation for " + labelText : labelText ? "Erase " + labelText + " and prepare" : "Choose or label a tape";
      form.dataset.viewOnly = existingRun ? "true" : "false";
    }
  }

  function setTapeInitializeProgress(form, step, detail) {
    const progress = form.querySelector("#tape-init-progress");
    progress.hidden = false;
    progress.innerHTML = '<span class="spinner" aria-hidden="true"></span><div><strong>' + esc(step) + '</strong><small>' + esc(detail) + "</small></div>";
  }

  function tapeInitializeEligibleRecord(labelText, generation, barcode) {
    const record = state.data.media.find((item) => String(mediaName(item)) === String(labelText));
    if (!record) return null;
    const expectedBarcode = String(barcode || "").trim();
    const recordedBarcode = String(pick(record, "barcode") || "").trim();
    if (record.worm === true || expectedBarcode !== recordedBarcode || (generation && Number(pick(record, "media_generation", "generation")) !== Number(generation)) || !qualificationMedia().some((item) => recordId(item) === recordId(record))) return null;
    return record;
  }

  async function submitTapeInitialization(form) {
    const submit = form.querySelector('[type="submit"]');
    const errorBox = form.querySelector("#tape-init-error");
    const driveId = String(form.elements.drive_id.value || "");
    let drive = state.data.drives.find((item) => recordId(item) === driveId);
    const expectedStableId = String(pick(drive, "stable_id") || "");
    const expectedGeneration = loadedTapeGeneration(drive);
    const expectedLoadedId = detectedCartridgeId(drive);
    const expectedVolume = pick(drive && drive.health, "loaded_tape_volume_name");
    const viewOnly = form.dataset.viewOnly === "true";
    const labelText = tapeInitializeLabel(form);
    const expectedConfirmation = "DESTROY " + labelText + " WITH TAPESCALE NATIVE TEST";
    const initialBlocker = tapeInitializeDriveBlocker(drive);
    const activeAtSubmit = activeQualificationForDrive(driveId);
    const selectedExistingCartridgeId = form.elements.media_mode.value === "existing" ? String(form.elements.cartridge_id.value || "") : "";
    const resumeRunId = activeAtSubmit
      && String(pick(activeAtSubmit, "cartridge_id")) === selectedExistingCartridgeId
      && String(pick(activeAtSubmit, "expected_cartridge_label", "cartridge_label")) === labelText
      ? recordId(activeAtSubmit)
      : null;
    if (!drive || (initialBlocker && !activeQualificationForDrive(driveId))) {
      errorBox.textContent = initialBlocker || "Select a valid loaded drive.";
      errorBox.hidden = false;
      return;
    }
    if (!labelText) {
      errorBox.textContent = "Choose or register the scratch tape loaded in the drive.";
      errorBox.hidden = false;
      return;
    }
    if (activeAtSubmit && !resumeRunId) {
      errorBox.textContent = "This drive already has a different destructive qualification in progress. Resume its exact cartridge or wait for it to finish.";
      errorBox.hidden = false;
      return;
    }
    submit.disabled = true;
    submit.textContent = "Preparing tape…";
    errorBox.hidden = true;
    try {
      if (drive.reconciled !== true) {
        setTapeInitializeProgress(form, "Reconciling the only loaded drive", "TapeScale rechecks the stable identity and observed non-rewinding device path before continuing.");
        try {
          await request("/drives/" + encodeURIComponent(driveId) + "/reconcile", {
            method: "POST",
            headers: { Accept: "application/json", "Content-Type": "application/json" },
            body: JSON.stringify({ stable_id: expectedStableId })
          });
        } catch (error) {
          await loadOne("drives");
          drive = state.data.drives.find((item) => recordId(item) === driveId);
          if (!drive || drive.reconciled !== true) throw error;
        }
        await loadOne("drives");
        drive = state.data.drives.find((item) => recordId(item) === driveId);
        if (!drive || drive.reconciled !== true || String(pick(drive, "stable_id") || "") !== expectedStableId) {
          throw new Error("The exact drive identity did not remain reconciled.");
        }
      }

      let cartridge;
      if (form.elements.media_mode.value === "new") {
        const generation = Number(form.elements.media_generation.value);
        const barcode = String(form.elements.barcode.value || "").trim();
        setTapeInitializeProgress(form, "Registering non-WORM scratch tape", "The inventory label is saved before the destructive setup test begins.");
        await loadOne("media");
        cartridge = tapeInitializeEligibleRecord(labelText, generation, barcode);
        if (!cartridge) {
          try {
            const response = await request(endpoints.media, {
              method: "POST",
              headers: { Accept: "application/json", "Content-Type": "application/json" },
              body: JSON.stringify({
                internal_label: labelText,
                barcode: barcode || null,
                media_generation: generation,
                media_format: "LTO-" + generation,
                worm: false
              })
            });
            cartridge = response && (response.media || response);
          } catch (error) {
            await loadOne("media");
            cartridge = tapeInitializeEligibleRecord(labelText, generation, barcode);
            if (!cartridge) throw error;
          }
          await loadOne("media");
          cartridge = tapeInitializeEligibleRecord(labelText, generation, barcode);
        }
      } else {
        cartridge = tapeInitializeMedia(driveId).find((item) => recordId(item) === String(form.elements.cartridge_id.value));
      }
      if (!tapeInitializeCartridgeAllowed(cartridge, driveId)) throw new Error("The selected cartridge is no longer eligible scratch media and has no exact active qualification to resume.");

      setTapeInitializeProgress(form, "Checking for an existing exact run", "Response-loss recovery prevents a second destructive qualification from being queued.");
      await Promise.all([loadOne("qualificationRuns"), loadOne("drives"), loadOne("media")]);
      if (!form.isConnected) return;
      if (state.errors.drives || state.errors.media || state.errors.qualificationRuns) {
        throw new Error("Could not verify current drive and cartridge records. Refresh before preparing this tape.");
      }
      drive = state.data.drives.find((item) => recordId(item) === driveId);
      cartridge = state.data.media.find((item) => recordId(item) === recordId(cartridge));
      if (!drive || !cartridge || String(mediaName(cartridge)) !== labelText || String(pick(drive, "stable_id")) !== expectedStableId) {
        throw new Error("The drive or inventory record changed. Close this form and verify the loaded tape.");
      }
      let run = resumeRunId ? state.data.qualificationRuns.find((item) => recordId(item) === resumeRunId) : exactQualificationRun(driveId, recordId(cartridge), labelText);
      if (resumeRunId && !run) {
        try {
          const detail = await request(endpoints.qualificationRuns + "/" + encodeURIComponent(resumeRunId));
          run = detail && (detail.run || detail);
        } catch (_) {
          throw new Error("The exact qualification being resumed could not be reloaded. No replacement destructive run was queued.");
        }
      }
      const otherActive = activeQualificationForDrive(driveId);
      if (!run && otherActive) throw new Error("This drive already has a different destructive qualification in progress.");
      if (run) clearTapeInitializeIdempotency(form, driveId, recordId(cartridge));
      if (!run) {
        if (viewOnly || tapeInitializeDriveBlocker(drive) || drive.reconciled !== true || !tapeInitializeCartridgeAllowed(cartridge, driveId)
          || loadedTapeGeneration(drive) !== expectedGeneration || detectedCartridgeId(drive) !== expectedLoadedId
          || pick(drive.health, "loaded_tape_volume_name") !== expectedVolume || tapeInitializeLabel(form) !== labelText) {
          throw new Error("The loaded tape or its eligibility changed. Close this window and check the drive again. No erase was requested.");
        }
        const stableId = String(pick(drive, "stable_id"));
        const idempotencyKey = tapeInitializeIdempotencyKey(form, driveId, stableId, recordId(cartridge), labelText);
        setTapeInitializeProgress(form, "Writing and verifying the tape ID", "The worker will erase, test, identify, read back, and rewind the tape before it becomes backup-ready.");
        try {
          const response = await request(endpoints.qualificationRuns, {
            method: "POST",
            headers: { Accept: "application/json", "Content-Type": "application/json" },
            body: JSON.stringify({
              drive_id: driveId,
              stable_id: stableId,
              cartridge_id: recordId(cartridge),
              cartridge_label: labelText,
              confirmation: expectedConfirmation,
              scratch_media_confirmed: true,
              destructive_overwrite_confirmed: true,
              idempotency_key: idempotencyKey
            })
          });
          run = response && response.run;
          if (!run) throw new Error("The durable qualification response did not include a run.");
          clearTapeInitializeIdempotency(form, driveId, recordId(cartridge));
        } catch (error) {
          await loadOne("qualificationRuns");
          run = exactQualificationRun(driveId, recordId(cartridge), labelText);
          if (run) clearTapeInitializeIdempotency(form, driveId, recordId(cartridge));
          if (!run) throw error;
        }
      }
      if (!run) throw new Error("The durable qualification response did not include a run.");
      rememberQualificationRun(run);
      if (String(run.state) === "passed" && !recoveryQualificationMatches(run, drive, cartridge)) {
        throw new Error("This preparation result belongs to an earlier tape state. Close this window and refresh the drive before continuing.");
      }
      if (state.pendingBackupSetup) {
        Object.assign(state.pendingBackupSetup, { driveId, cartridgeId: recordId(cartridge), runIdForPreparation: recordId(run), retries: 0 });
      }
      closeModal(true);
      state.settingsTab = "qualification";
      if (location.hash !== "#settings") location.hash = "#settings";
      updateChrome();
      render();
      scheduleQualificationPoll();
      live.textContent = "Tape setup is showing progress for " + labelText + ".";
      const runState = String(pick(run, "state") || "").toLowerCase();
      const activeRun = ["queued", "running"].includes(runState);
      toast(runState === "passed" ? "Tape is ready" : activeRun ? "Tape setup started" : "Tape setup did not pass", runState === "passed" ? "This exact drive and tape already passed setup; no duplicate destructive test was created." : activeRun ? "Keep the worker and tape drive online while setup finishes." : "Opening the retained result. No replacement destructive test was queued.");
      if (runState === "passed") await resumePendingBackupSetupIfReady();
    } catch (error) {
      errorBox.textContent = errorMessage(error);
      errorBox.hidden = false;
      const progress = form.querySelector("#tape-init-progress");
      if (progress) progress.hidden = true;
      submit.disabled = viewOnly;
      submit.textContent = viewOnly ? "Refresh required" : "Erase " + labelText + " and prepare";
    }
  }

  function qualificationRunDetail(run) {
    const result = run && run.result && typeof run.result === "object" ? run.result : {};
    const evidence = result.evidence && typeof result.evidence === "object" ? result.evidence : {};
    return pick(result, "detail") || pick(evidence, "detail");
  }

  function qualificationRunNotice(run) {
    if (!run) return "";
    const runState = String(pick(run, "state") || "queued").toLowerCase();
    const tone = runState === "passed" ? " success" : ["failed", "blocked"].includes(runState) ? " danger" : runState === "interrupted" ? " warning" : " info";
    const titles = {
      queued: "Tape preparation queued",
      running: "Tape preparation is running",
      passed: "Tape preparation passed",
      failed: "Tape preparation failed",
      blocked: "Tape preparation was blocked",
      interrupted: "Tape preparation was interrupted"
    };
    const cartridge = label(pick(run, "expected_cartridge_label"));
    const detail = qualificationRunDetail(run) || (runState === "queued"
      ? "The worker has not claimed this destructive run yet."
      : runState === "running"
        ? "Keep the worker and tape drive online. TapeScale is retaining evidence and will finish with a rewind-to-BOT check."
        : "Open the run record below for retained evidence.");
    return '<div class="notice' + tone + ' qualification-run-notice"><span class="notice-icon" aria-hidden="true">' + (runState === "passed" ? "✓" : runState === "running" ? "▶" : "!") + '</span><div class="notice-copy"><strong>' + esc(titles[runState] || "Tape preparation " + human(runState)) + '</strong><span>Scratch cartridge ' + esc(cartridge) + " · " + esc(detail) + '</span></div><button class="button button-small button-quiet" type="button" data-action="open-record" data-kind="qualificationRuns" data-id="' + esc(recordId(run)) + '">View evidence</button></div>';
  }

  function rememberQualificationRun(run) {
    if (!run || typeof run !== "object" || !recordId(run)) return;
    state.data.qualificationRuns = [run].concat(state.data.qualificationRuns.filter((item) => recordId(item) !== recordId(run)));
    state.received.add("qualificationRuns");
    delete state.errors.qualificationRuns;
  }

  function openQualification(button) {
    if (!button || !button.dataset.id) return;
    openTapeInitialization({ dataset: { driveId: String(button.dataset.id), mediaId: "" } });
  }

  function scheduleQualificationPoll() {
    if (state.qualificationPollTimer) window.clearTimeout(state.qualificationPollTimer);
    const active = state.data.qualificationRuns.some((run) => ["queued", "running"].includes(String(pick(run, "state"))));
    const pending = state.pendingBackupSetup;
    const waitingForProbe = pending && pending.runIdForPreparation && pending.retries < 20;
    if (!active && !waitingForProbe) {
      state.qualificationPollTimer = null;
      return;
    }
    state.qualificationPollTimer = window.setTimeout(async () => {
      await Promise.all([loadOne("qualificationRuns"), loadOne("drives"), loadOne("media")]);
      if (waitingForProbe && state.pendingBackupSetup === pending) {
        const run = state.data.qualificationRuns.find((item) => recordId(item) === pending.runIdForPreparation);
        if (!run || !["queued", "running"].includes(run.state)) {
          pending.retries += 1;
          if (run && run.state === "passed" && await resumePendingBackupSetupIfReady()) return;
          if ((run && run.state !== "passed") || pending.retries >= 20) state.pendingBackupSetup = null;
        }
      }
      updateChrome();
      render();
      scheduleQualificationPoll();
    }, 5000);
  }

  async function reconcileDrive(button) {
    const id = button.dataset.id;
    const stableId = button.dataset.stableId;
    if (!id || !stableId || !window.confirm("Trust this exact SAS drive identity? A path, firmware, or identity change will require reconciliation again.")) return;
    button.disabled = true;
    button.textContent = "Checking…";
    try {
      await request("/drives/" + encodeURIComponent(id) + "/reconcile", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({ stable_id: stableId })
      });
      await Promise.all([loadOne("drives"), loadOne("preflight")]);
      updateChrome();
      render();
      toast("Drive identity trusted", "TapeScale will block the drive again if its path, firmware, or stable identity changes.");
    } catch (error) {
      button.disabled = false;
      button.textContent = "Trust identity";
      toast("Drive reconciliation failed", errorMessage(error));
    }
  }

  async function queueDriveMotion(button) {
    const id = button.dataset.id;
    const stableId = button.dataset.stableId;
    const action = String(button.dataset.motion || "").toLowerCase();
    const driveLabel = button.dataset.driveLabel || stableId;
    if (!id || !stableId || !["rewind", "unload"].includes(action)) return;
    const description = action === "unload"
      ? "UNLOAD will rewind and put the loaded tape offline in " + driveLabel + "; the drive may physically eject it."
      : "REWIND will physically move the loaded tape to beginning-of-tape in " + driveLabel + ".";
    const warning = " Linux may finalize a prior write by writing a filemark before this motion. Continue only with a designated scratch cartridge. TapeScale issues no data-write command, but cannot promise unchanged media.";
    if (!window.confirm(description + warning + " Continue?")) return;
    button.disabled = true;
    button.textContent = "Queueing…";
    try {
      await request("/drives/" + encodeURIComponent(id) + "/actions", {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/json" },
        body: JSON.stringify({
          stable_id: stableId,
          action,
          confirmation: action.toUpperCase() + " SCRATCH MEDIA; PRIOR WRITE MAY BE FINALIZED",
          scratch_media_confirmed: true
        })
      });
      await loadOne("drives");
      updateChrome();
      render();
      toast(human(action) + " queued", "The worker will recheck the exact drive identity and execute this attended scratch-media motion request.");
      window.setTimeout(async () => {
        await loadOne("drives");
        updateChrome();
        render();
      }, 6500);
    } catch (error) {
      button.disabled = false;
      button.textContent = human(action);
      toast(human(action) + " was not queued", errorMessage(error));
    }
  }

  function toast(title, message) {
    const region = document.querySelector("#toast-region");
    const element = document.createElement("div");
    element.className = "toast";
    element.innerHTML = '<span aria-hidden="true">✓</span><div><strong>' + esc(title) + '</strong><span>' + esc(message) + '</span></div><button type="button" data-action="close-toast" aria-label="Dismiss">&times;</button>';
    region.append(element);
    window.setTimeout(() => element.remove(), 5000);
  }

  function showActions() {
    const overview = state.data.overview;
    const actions = managementActions();
    const boundedWarning = overview.actions_truncated
      ? '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>The system action list is bounded</strong><span>The server reports ' + esc(overview.actions_total) + ' system actions; additional items may appear after visible work is resolved.</span></div></div>'
      : "";
    const body = actions.length ? '<ul class="action-list">' + actions.map(renderActionItem).join("") + "</ul>" + boundedWarning : '<p>No backup or system action currently needs attention.</p>';
    openModal("Current work and notifications", body);
  }

  function showPreflight() {
    openModal("Preflight", state.data.preflight ? renderPreflight() : "<p>No preflight result is available.</p>");
  }

  document.addEventListener("click", (event) => {
    const target = event.target.closest("[data-action]");
    if (!target) return;
    const action = target.dataset.action;
    if (action === "open-nav") shell.classList.add("nav-open");
    if (action === "close-nav") shell.classList.remove("nav-open");
    if (action === "refresh") refreshCurrentRoute();
    if (action === "create-backup-profile") openBackupProfile(target.dataset.profileId);
    if (action === "open-source-browser") openSourceBrowser(target.dataset.browserTarget || "backup");
    if (action === "close-source-browser") closeSourceBrowser();
    if (action === "source-browser-navigate") loadSourceBrowser(target.dataset.path || "", true);
    if (action === "use-snapshot") loadSourceBrowser(target.dataset.path, false, true);
    if (action === "select-source-directory") selectSourceDirectory();
    if (action === "choose-backup-snapshot") {
      const run = state.data.backupRuns.find((item) => recordId(item) === target.dataset.runId);
      closeModal();
      openBackupProfile(target.dataset.profileId || pick(run, "profile_id", "backup_profile_id"));
    }
    if (action === "start-backup") openStartBackup(target.dataset.profileId);
    if (action === "select-backup-run") selectBackupRun(target.dataset.id);
    if (action === "retry-backup-run") loadBackupRunDetail(target.dataset.id, true);
    if (action === "assign-backup-media") openAssignBackupMedia(target.dataset.id);
    if (action === "prepare-backup-tape") prepareBackupTape(target);
    if (action === "refresh-backup-readiness") refreshBackupReadiness(target);
    if (action === "cancel-backup-run") openCancelBackupRun(target.dataset.id);
    if (action === "release-spool") releaseSpool(target);
    if (action === "delete-backup-run") openDeleteBackupRun(target.dataset.id);
    if (action === "add-media") openAddMedia();
    if (action === "initialize-tape") refreshTapeInitialization(target);
    if (action === "create-media-pool") openMediaPoolForm();
    if (action === "select-media") selectMedia(target.dataset.id);
    if (action === "retry-media-detail") loadMediaDetail(target.dataset.id, true);
    if (action === "assign-media-pool") openMediaPoolAssignment(target.dataset.id);
    if (action === "add-media-hold") openMediaHoldForm(target.dataset.id);
    if (action === "release-media-hold") openMediaHoldRelease(target.dataset.mediaId, target.dataset.holdId);
    if (action === "open-media-reuse") openMediaReuseEvaluation(target.dataset.id);
    if (action === "open-recovery-profile") openRecoveryProfile();
    if (action === "open-recovery-run") openRecoveryRun(target.dataset.profileId || null);
    if (action === "select-recovery-exercise") selectRecoveryExercise(target.dataset.id);
    if (action === "select-recovery-point") selectRecoveryPoint(target.dataset.id);
    if (action === "browse-backup-files") browseBackupFiles(target.dataset.id);
    if (action === "add-location") openLocationForm();
    if (action === "plan-movement") openMovementForm();
    if (action === "select-movement") selectMovement(target.dataset.id);
    if (action === "retry-movement") loadMovementDetail(target.dataset.id, true);
    if (action === "confirm-custody") openCustodyConfirmation(target);
    if (action === "cancel-movement") openCancelMovement(target.dataset.id);
    if (action === "correct-custody") openCustodyCorrection(target);
    if (action === "print-movement-manifest") printMovementManifest();
    if (action === "retry-recovery-point") loadRecoveryPointDetail(target.dataset.id, true);
    if (action === "open-recovery-files") openRecoveryPointFiles(target.dataset.id);
    if (action === "close-recovery-files") closeRecoveryPointFiles(target.dataset.id);
    if (action === "recovery-files-navigate") loadRecoveryPointFiles(target.dataset.id, target.dataset.path || "", true);
    if (action === "toggle-recovery-restore-path") toggleRecoveryRestorePath(target.dataset.id, target.dataset.path);
    if (action === "clear-recovery-restore-selection") clearRecoveryRestoreSelection(target.dataset.id);
    if (action === "plan-selected-restore" && recoveryRestoreSelection(target.dataset.id).length) openRestorePlan(target.dataset.id, recoveryRestoreSelectionContract(target.dataset.id));
    if (action === "cancel-native-restore") cancelNativeRestore(target);
    if (action === "download-recovery-evidence") downloadRecoveryEvidence(target);
    if (action === "open-restore-plan") openRestorePlan(target.dataset.id, { kind: "complete_point", paths: [] });
    if (action === "revise-restore-plan") openRestorePlan(target.dataset.id, state.restorePlanDrafts[target.dataset.id] && state.restorePlanDrafts[target.dataset.id].selection || { kind: "complete_point", paths: [] });
    if (action === "open-restore-rehearsal") openRestoreRehearsal(target.dataset.planId);
    if (action === "select-restore-rehearsal") selectRestoreRehearsal(target.dataset.id);
    if (action === "open-restore-media-handoff") openRestoreMediaHandoff(target.dataset.id);
    if (action === "open-cancel-restore-rehearsal") openCancelRestoreRehearsal(target.dataset.id);
    if (action === "download-restore-rehearsal-evidence") downloadRestoreRehearsalEvidence(target);
    if (action === "open-qualification") openQualification(target);
    if (action === "reconcile-drive") reconcileDrive(target);
    if (action === "drive-motion") queueDriveMotion(target);
    if (action === "close-modal") closeModal();
    if (action === "close-drawer") closeDrawer();
    if (action === "open-record") openRecord(target.dataset.kind, target.dataset.id);
    if (action === "settings-tab") {
      state.settingsTab = target.dataset.tab;
      render();
    }
    if (action === "notifications") showActions();
    if (action === "show-preflight") showPreflight();
    if (action === "site-menu") openModal("Protection site", "<p>" + esc(document.querySelector("#site-name").textContent) + "</p>");
    if (action === "user-menu") openModal("Local console access", '<div class="notice warning"><span class="notice-icon" aria-hidden="true">!</span><div class="notice-copy"><strong>No application sign-in</strong><span>TapeScale Alpha does not provide application authentication for this local console. Restrict it to a trusted management network or place it behind an authenticating reverse proxy.</span></div></div>');
    if (action === "close-toast") target.closest(".toast").remove();
  });

  document.addEventListener("submit", (event) => {
    if (event.target.id === "tape-initialize-form") {
      event.preventDefault();
      submitTapeInitialization(event.target);
    }
    if (event.target.id === "backup-profile-form") {
      event.preventDefault();
      submitBackupProfile(event.target);
    }
    if (event.target.id === "start-backup-form") {
      event.preventDefault();
      submitStartBackup(event.target);
    }
    if (event.target.id === "backup-media-form") {
      event.preventDefault();
      submitBackupMedia(event.target);
    }
    if (event.target.id === "cancel-backup-form") {
      event.preventDefault();
      submitCancelBackup(event.target);
    }
    if (event.target.id === "delete-backup-form") {
      event.preventDefault();
      submitDeleteBackup(event.target);
    }
    if (event.target.id === "recovery-profile-form") {
      event.preventDefault();
      submitRecoveryProfile(event.target);
    }
    if (event.target.id === "recovery-exercise-form") {
      event.preventDefault();
      submitRecoveryExercise(event.target);
    }
    if (event.target.id === "add-media-form") {
      event.preventDefault();
      submitMedia(event.target);
    }
    if (event.target.id === "media-pool-form") {
      event.preventDefault();
      submitMediaPool(event.target);
    }
    if (event.target.id === "media-pool-assignment-form") {
      event.preventDefault();
      submitMediaPoolAssignment(event.target);
    }
    if (event.target.id === "media-hold-form") {
      event.preventDefault();
      submitMediaHold(event.target);
    }
    if (event.target.id === "media-hold-release-form") {
      event.preventDefault();
      submitMediaHoldRelease(event.target);
    }
    if (event.target.id === "media-reuse-form") {
      event.preventDefault();
      submitMediaReuseEvaluation(event.target);
    }
    if (event.target.id === "restore-plan-form") {
      event.preventDefault();
      submitRestorePlan(event.target);
    }
    if (event.target.id === "restore-rehearsal-form") {
      event.preventDefault();
      submitRestoreRehearsal(event.target);
    }
    if (event.target.id === "restore-media-handoff-form") {
      event.preventDefault();
      submitRestoreMediaHandoff(event.target);
    }
    if (event.target.id === "cancel-restore-rehearsal-form") {
      event.preventDefault();
      submitCancelRestoreRehearsal(event.target);
    }
    if (event.target.id === "location-form") {
      event.preventDefault();
      submitLocation(event.target);
    }
    if (event.target.id === "movement-form") {
      event.preventDefault();
      submitMovement(event.target);
    }
    if (event.target.id === "custody-confirm-form") {
      event.preventDefault();
      submitCustodyConfirmation(event.target);
    }
    if (event.target.id === "cancel-movement-form") {
      event.preventDefault();
      submitCancelMovement(event.target);
    }
    if (event.target.id === "custody-correction-form") {
      event.preventDefault();
      submitCustodyCorrection(event.target);
    }
  });

  document.addEventListener("input", (event) => {
    if (["tape-init-label", "tape-init-barcode"].includes(event.target.id)) {
      resetTapeInitializeAssertions(event.target.form, false);
      updateTapeInitializeForm(event.target.form);
    }
    if (["backup-source-subpath", "recovery-source-subpath"].includes(event.target.id)) {
      const summaryId = event.target.id === "recovery-source-subpath" ? "recovery-source-selection" : "backup-source-selection";
      const summary = document.getElementById(summaryId);
      if (summary && event.target.value.trim() !== sourceBrowserPath) summary.hidden = true;
    }
    if (event.target.id === "backup-search") {
      state.backupQuery = event.target.value;
      applyBackupFilters();
    }
    if (event.target.id === "vault-search") {
      state.recoveryPointQuery = event.target.value;
      applyRecoveryPointFilters();
    }
    if (event.target.id === "media-search") {
      state.mediaQuery = event.target.value;
      applyMediaFilters();
    }
  });

  document.addEventListener("change", (event) => {
    if (["tape-init-drive", "tape-init-media-mode", "tape-init-cartridge", "tape-init-generation"].includes(event.target.id)) {
      resetTapeInitializeAssertions(event.target.form, event.target.id === "tape-init-drive");
      updateTapeInitializeForm(event.target.form);
    }
    if (event.target.id === "backup-media-drive") updateBackupMediaForDrive(event.target.form);
    if (event.target.id === "backup-media-cartridge") updateBackupMediaConfirmation(event.target.form);
    if (event.target.id === "start-backup-drive") updateStartBackupTape(event.target.form);
    if (event.target.id === "start-backup-cartridge") updateStartBackupTape(event.target.form);
    if (["backup-compression", "backup-delivery-direct", "backup-delivery-disk-spool", "backup-media-spanning"].includes(event.target.id)) updateBackupProfileOptions(event.target.form);
    if (event.target.id === "backup-state-filter") {
      state.backupStateFilter = event.target.value;
      applyBackupFilters();
    }
    if (event.target.id === "media-hold-kind") updateMediaHoldExpiry(event.target.form);
    if (event.target.id === "recovery-run-drive") updateRecoveryRunMediaOptions(event.target.form);
    if (["recovery-run-profile", "recovery-run-cartridge"].includes(event.target.id)) updateRecoveryRunConfirmation(event.target.form);
    if (event.target.id === "vault-status-filter") {
      state.recoveryPointStatus = event.target.value;
      applyRecoveryPointFilters();
    }
    if (event.target.id === "vault-representation-filter") {
      state.recoveryPointRepresentation = event.target.value;
      applyRecoveryPointFilters();
    }
    if (event.target.id === "media-pool-filter") {
      state.mediaPoolFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "media-status-filter") {
      state.mediaStatusFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "media-location-filter") {
      state.mediaLocationFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "media-identity-filter") {
      state.mediaIdentityFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "media-health-filter") {
      state.mediaHealthFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "media-protection-filter") {
      state.mediaProtectionFilter = event.target.value;
      applyMediaFilters();
    }
    if (event.target.id === "restore-conflict-policy") {
      const warning = document.querySelector("#restore-replace-warning");
      if (warning) warning.hidden = event.target.value !== "replace";
    }
    if (event.target.id === "movement-source") updateMovementMediaChoices(event.target.form);
    if (event.target.name === "movement_cartridge") updateCustodyActionButtons();
    if (event.target.id === "custody-select-all") {
      document.querySelectorAll('[name="movement_cartridge"]:not(:disabled)').forEach((input) => { input.checked = event.target.checked; });
      updateCustodyActionButtons();
    }
  });

  document.addEventListener("keydown", (event) => {
    if (event.key === "Tab" && !modalLayer.hidden) {
      const focusable = Array.from(modalLayer.querySelectorAll("a[href], button:not([disabled]), input:not([type='hidden']):not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex='-1'])"))
        .filter((element) => !element.hidden && element.getAttribute("aria-hidden") !== "true" && element.getClientRects().length > 0);
      if (!focusable.length) {
        event.preventDefault();
      } else {
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (event.shiftKey && (document.activeElement === first || !modalLayer.contains(document.activeElement))) {
          event.preventDefault();
          last.focus();
        } else if (!event.shiftKey && (document.activeElement === last || !modalLayer.contains(document.activeElement))) {
          event.preventDefault();
          first.focus();
        }
      }
    }
    if (event.key === "Escape") {
      closeModal();
      closeDrawer();
      shell.classList.remove("nav-open");
    }
    if ((event.key === "Enter" || event.key === " ") && event.target.matches("tr[data-action='open-record'], tr[data-action='select-backup-run'], tr[data-action='select-recovery-exercise'], tr[data-action='select-recovery-point']")) event.target.click();
  });

  modalLayer.addEventListener("click", (event) => {
    if (event.target === modalLayer) closeModal();
  });
  drawerLayer.addEventListener("click", (event) => {
    if (event.target === drawerLayer) closeDrawer();
  });
  window.addEventListener("hashchange", () => {
    shell.classList.remove("nav-open");
    closeModal();
    closeDrawer();
    render();
    main.focus();
    if (state.route === "recovery-lab") {
      const exercise = selectedRecoveryExercise();
      const id = recordId(exercise);
      if (id && !state.data.recoveryExerciseDetails[id]) {
        loadRecoveryExerciseDetail(id).then(() => {
          if (state.route === "recovery-lab") {
            updateChrome();
            render();
          }
        });
      }
    }
    if (state.route === "restore") {
      const point = selectedRecoveryPoint();
      const id = recordId(point);
      if (id && !state.data.recoveryPointDetails[id]) loadRecoveryPointDetail(id);
      const rehearsal = selectedRestoreRehearsal();
      const rehearsalId = recordId(rehearsal);
      if (rehearsalId && !state.data.restoreRehearsalDetails[rehearsalId]) loadRestoreRehearsalDetail(rehearsalId);
    }
    if (state.route === "movements") {
      const movement = selectedMovement();
      const id = recordId(movement);
      if (id && !state.data.movementDetails[id]) loadMovementDetail(id);
    }
    if (state.route === "tapes") {
      const media = selectedMedia();
      const id = recordId(media);
      if (id && !state.data.mediaDetails[id]) loadMediaDetail(id);
    }
    if (state.route === "jobs") {
      const run = selectedBackupRun();
      const id = backupRunRouteId() || recordId(run);
      if (id && !state.data.backupRunDetails[id]) loadBackupRunDetail(id);
    }
  });

  updateChrome();
  loadAll(true).then(() => {
    live.textContent = "TapeScale data loaded.";
  });
})();
