(function () {
  'use strict';

  /* ---------- Sub-tabs (Install OS, MCP clients, etc.) ---------- */
  document.querySelectorAll('.tabs').forEach(group => {
    const tabs = group.querySelectorAll('.tab');
    const panels = group.querySelectorAll('.tab-panel');
    tabs.forEach(tab => {
      tab.addEventListener('click', () => {
        const target = tab.getAttribute('data-tab');
        tabs.forEach(t => t.classList.toggle('active', t === tab));
        panels.forEach(p => p.classList.toggle('active', p.getAttribute('data-panel') === target));
      });
    });
  });

  /* ---------- Copy buttons (minimal icon) ---------- */
  const COPY_ICON = '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>';
  const CHECK_ICON = '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><polyline points="20 6 9 17 4 12"/></svg>';

  document.querySelectorAll('.copy').forEach(btn => {
    const codeBox = btn.closest('.code');
    const headLabel = (codeBox && codeBox.querySelector('.code-head > span')?.textContent || '').trim().toLowerCase();
    if (headLabel === 'terminal' || headLabel === 'powershell' || headLabel === 'sh') {
      const preCode = codeBox.querySelector('pre code');
      if (preCode) preCode.classList.add('is-term');
    }
    btn.innerHTML = COPY_ICON;
    btn.setAttribute('title', 'Copy');
    btn.addEventListener('click', async () => {
      const code = btn.closest('.code').querySelector('pre code');
      try {
        await navigator.clipboard.writeText(code ? code.textContent : '');
        btn.innerHTML = CHECK_ICON;
        btn.classList.add('copied');
        setTimeout(() => { btn.innerHTML = COPY_ICON; btn.classList.remove('copied'); }, 1400);
      } catch (e) {
        btn.textContent = '!';
        setTimeout(() => { btn.innerHTML = COPY_ICON; }, 1400);
      }
    });
  });

  /* ---------- Quickstart Mode Switch (CLI default | Desktop App) ---------- */
  const modeBtns = document.querySelectorAll('.seg-btn[data-qsmode]');
  const modePanels = document.querySelectorAll('.qs-mode-panel');
  if (modeBtns.length) {
    modeBtns.forEach(btn => {
      btn.addEventListener('click', () => {
        const m = btn.getAttribute('data-qsmode');
        modeBtns.forEach(b => b.classList.toggle('active', b === btn));
        modePanels.forEach(p => p.classList.toggle('active', p.getAttribute('data-qspanel') === m));
      });
    });
  }

  /* ---------- Interactive Profile Picker (CLI Quickstart) ---------- */
  const PROFILES = {
    'lean-a16': {
      api: '36',
      flavor: 'default',
      avd: 'dev_a16',
      note: 'Pure AOSP Android 16 (1.5 GB RAM, zero Google bloat).'
    },
    'lean-a15': {
      api: '35',
      flavor: 'default',
      avd: 'dev_a15',
      note: 'Pure AOSP Android 15 (1.5 GB RAM, proven compatibility).'
    },
    'pixel-a15': {
      api: '35',
      flavor: 'google_apis_playstore',
      avd: 'pixel_a15',
      note: 'Android 15 with Play Store, Sign-In, Maps & Firebase (2.0 GB RAM).'
    }
  };

  const qsCreateCode = document.getElementById('qsCreateCode');
  const qsDaemonCode = document.getElementById('qsDaemonCode');
  const qsProfileNote = document.getElementById('qsProfileNote');

  function setProfile(id) {
    const p = PROFILES[id];
    if (!p) return;
    document.querySelectorAll('.p-card').forEach(c => {
      c.classList.toggle('active', c.getAttribute('data-profile') === id);
    });
    if (qsCreateCode) {
      qsCreateCode.textContent = `andromeda install-image ${p.api} ${p.flavor}\nandromeda create ${p.avd} --profile ${id}`;
    }
    if (qsDaemonCode) {
      qsDaemonCode.textContent = `andromeda daemon up ${p.avd} --windowed\nandromeda daemon freeze ${p.avd}\nandromeda daemon down ${p.avd}`;
    }
    if (qsProfileNote) qsProfileNote.textContent = p.note;
  }

  document.querySelectorAll('.p-card').forEach(card => {
    card.addEventListener('click', () => setProfile(card.getAttribute('data-profile')));
  });
  if (qsCreateCode) setProfile('lean-a16');

  /* ---------- Benchmark Chart (with deltas & editorial takeaways) ---------- */
  const METRICS = {
    disk: {
      title: 'Total disk footprint (AVD + OS image)',
      note: 'Lower is better. Andromeda AVDs measured after daemon down purges the Quickboot snapshot.',
      takeaway: '<strong>Why it shrinks:</strong> <code>lean_a16</code> uses a pure AOSP image (~1.91 GB) and <code>daemon down</code> purges the ~1.5 to 2 GB Quickboot snapshot that normal close leaves behind.',
      max: 12,
      unit: ' GB',
      rows: [
        { label: 'Pixel_6 (Stock / Opt.)', value: 11.26, color: '#3a3f4b', delta: 'existing AVD' },
        { label: 'pixel_a15 (Play Store ON)', value: 3.16, color: '#b4bccb', delta: '2.11 GB img', recommended: true },
        { label: 'lean_a16 (Pure AOSP, as-is)', value: 2.63, color: '#ffffff', delta: '1.91 GB img' }
      ]
    },
    ram: {
      title: 'Host RAM after 60s idle (Working Set)',
      note: 'Lower is better. pixel_a15 Opt vs. Unopt measured on 12-thread / 7.3 GB host; Pixel_6 & lean_a16 on 16-thread / 15.64 GB host.',
      takeaway: '<strong>Apples-to-apples A15:</strong> optimizing <code>pixel_a15</code> trimmed <strong>358 MB</strong> of host Working Set (1,994.4 to 1,636.4 MB). Use <strong>Freeze</strong> (0 MB) to reclaim 100% of host RAM.',
      max: 3600,
      unit: ' MB',
      rows: [
        { label: 'Pixel_6 (Stock)', value: 3245, color: '#3a3f4b', delta: 'baseline' },
        { label: 'Pixel_6 (Optimized)', value: 3277, color: '#687082', delta: '+1.0%' },
        { label: 'pixel_a15 (Unoptimized)', value: 1994.4, color: '#687082', delta: 'A15 baseline' },
        { label: 'pixel_a15 (Optimized)', value: 1636.4, color: '#b4bccb', delta: '-18.0%', recommended: true },
        { label: 'lean_a16 (Pure AOSP, as-is)', value: 2656, color: '#ffffff', delta: '1.5 GB guest' }
      ]
    },
    cpu: {
      title: 'Idle host CPU % (25s avg, 60s settled)',
      note: 'Lower is better. Each pair compared against its own unoptimized baseline (normalized across host CPU threads).',
      takeaway: '<strong>Same-AVD wins:</strong> pausing background Google bloat cut <code>Pixel_6</code> idle CPU by <strong>78.7%</strong> (23.33% to 4.96%) and <code>pixel_a15</code> by <strong>87.9%</strong> (35.05% to 4.24%). <code>lean_a16</code> idles at <strong>2.43%</strong> out of the box.',
      max: 38,
      unit: '%',
      rows: [
        { label: 'pixel_a15 (Unoptimized)', value: 35.05, color: '#687082', delta: 'A15 baseline' },
        { label: 'pixel_a15 (Optimized)', value: 4.24, color: '#b4bccb', delta: '-87.9%', recommended: true },
        { label: 'Pixel_6 (Stock)', value: 23.33, color: '#3a3f4b', delta: 'Pixel_6 baseline' },
        { label: 'Pixel_6 (Optimized)', value: 4.96, color: '#687082', delta: '-78.7%' },
        { label: 'lean_a16 (Pure AOSP, as-is)', value: 2.43, color: '#ffffff', delta: 'pure AOSP' }
      ]
    },
    boot: {
      title: 'Cold boot time (sys.boot_completed=1)',
      note: 'Lower is better. Excludes first-ever initialization boot.',
      takeaway: '<strong>Daily workflow:</strong> cold boot is only for the first run. With <code>daemon freeze</code>, resuming takes <strong>4.11 s</strong> on <code>pixel_a15</code> and <strong>4.66 s</strong> on <code>lean_a16</code>.',
      max: 80,
      unit: ' s',
      rows: [
        { label: 'Pixel_6 (Stock)', value: 61.61, color: '#3a3f4b', delta: 'Pixel_6 baseline' },
        { label: 'Pixel_6 (Optimized 1st boot)', value: 69.54, color: '#687082', delta: '+12.9%' },
        { label: 'pixel_a15 (Unoptimized)', value: 47.91, color: '#687082', delta: 'A15 baseline' },
        { label: 'pixel_a15 (Optimized)', value: 52.10, color: '#b4bccb', delta: '+8.7%', recommended: true },
        { label: 'lean_a16 (Pure AOSP, as-is)', value: 49.79, color: '#ffffff', delta: 'pure AOSP' }
      ]
    }
  };

  const chartTitle = document.getElementById('chartTitle');
  const chartNote = document.getElementById('chartNote');
  const chartBars = document.getElementById('chartBars');
  const chartTakeaway = document.getElementById('chartTakeaway');

  function renderChart(key) {
    const m = METRICS[key];
    if (!m || !chartBars) return;
    chartTitle.textContent = m.title;
    chartNote.textContent = m.note;
    chartBars.innerHTML = m.rows.map(r => {
      const pct = Math.max(4, Math.min(100, (r.value / m.max) * 100));
      const tag = r.recommended ? '<span class="chip chip-forest">recommended</span>' : '';
      const deltaCls = r.delta.includes('baseline')
        ? ' is-base'
        : r.delta.startsWith('-')
          ? ' is-best'
          : '';
      return `<div class="bar-row">
        <div class="bar-meta">
          <span class="bar-name${r.recommended ? ' is-best' : ''}">${r.label} ${tag}</span>
          <span class="bar-val">${r.value}${m.unit}<span class="bar-delta${deltaCls}">${r.delta}</span></span>
        </div>
        <div class="bar-track"><div class="bar-fill" style="width:${pct}%;background:${r.color}"></div></div>
      </div>`;
    }).join('');
    if (chartTakeaway) chartTakeaway.innerHTML = m.takeaway;
  }

  document.querySelectorAll('.metric-btn').forEach(btn => {
    btn.addEventListener('click', () => {
      document.querySelectorAll('.metric-btn').forEach(b => b.classList.toggle('active', b === btn));
      renderChart(btn.getAttribute('data-metric'));
    });
  });
  if (chartBars) renderChart('disk');

  /* ---------- All 38 MCP Tools (verified 1:1 with packages/mcp/src/server.ts), Grouped ---------- */
  const MCP_GROUPS = [
    {
      title: 'Devices & Lifecycle',
      note: 'Create, inspect, start, stop & freeze AVDs',
      tools: [
        { name: 'list_devices', tier: 'observe', desc: 'List Andromeda AVDs with state, specs, disk size, and ADB serial.' },
        { name: 'get_device_status', tier: 'observe', desc: 'Get status and metadata for one AVD.' },
        { name: 'list_profiles', tier: 'observe', desc: 'List built-in presets (lean-a16, lean-a15, pixel-a15).' },
        { name: 'create_device', tier: 'interact', desc: 'Create an AVD from a preset or custom specs.' },
        { name: 'start_device', tier: 'interact', desc: 'Start or Quickboot-resume an AVD under daemon supervision.' },
        { name: 'stop_device', tier: 'interact', desc: 'Stop a running AVD and terminate child emulator processes.' },
        { name: 'freeze_device', tier: 'interact', desc: 'Save Quickboot snapshot and stop AVD (0 MB RAM, 0% CPU).' },
        { name: 'inspect_storage', tier: 'observe', desc: 'Inspect disk usage across AVDs, snapshots, logs, and temp dirs.' }
      ]
    },
    {
      title: 'Apps & Permissions',
      note: 'Install, launch, clear data & Play Store control',
      tools: [
        { name: 'list_installed_apps', tier: 'observe', desc: 'List installed packages on an AVD (auto-wakes frozen).' },
        { name: 'get_app_info', tier: 'observe', desc: 'Get versionName, versionCode, targetSdk/minSdk, and live PIDs.' },
        { name: 'install_apk', tier: 'interact', desc: 'Install an .apk onto an AVD (auto-wakes frozen).' },
        { name: 'uninstall_app', tier: 'interact', desc: 'Uninstall an Android package (auto-wakes frozen).' },
        { name: 'launch_app', tier: 'interact', desc: 'Launch an installed app by package or explicit activity.' },
        { name: 'stop_app', tier: 'interact', desc: 'Force-stop a running app on an AVD.' },
        { name: 'clear_app_data', tier: 'interact', desc: 'Clear app storage, cache, and permissions (pm clear).' },
        { name: 'set_app_permission', tier: 'interact', desc: 'Grant or revoke a runtime Android permission.' },
        { name: 'set_playstore_enabled', tier: 'interact', desc: 'Enable or pause Play Store (com.android.vending).' }
      ]
    },
    {
      title: 'UI & Input',
      note: 'Compact XML hierarchy & touch/key automation',
      tools: [
        { name: 'get_ui_hierarchy', tier: 'observe', desc: 'Compact Android UI nodes with tap centers (raw=true for full XML).' },
        { name: 'tap', tier: 'interact', desc: 'Tap pixel coordinates (x, y) on an AVD.' },
        { name: 'long_press', tier: 'interact', desc: 'Long-press (x, y) for duration_ms (default 800 ms).' },
        { name: 'swipe', tier: 'interact', desc: 'Swipe from (x1, y1) to (x2, y2) over duration_ms.' },
        { name: 'type_text', tier: 'interact', desc: 'Type text into the focused field on an AVD.' },
        { name: 'press_key', tier: 'interact', desc: 'Send Android keyevent (e.g. KEYCODE_BACK, KEYCODE_HOME).' },
        { name: 'open_url', tier: 'interact', desc: 'Open a deep link, custom URI, or HTTP/HTTPS URL.' }
      ]
    },
    {
      title: 'Logs & Diagnostics',
      note: 'Logcat, crash buffers, active window & frame timing',
      tools: [
        { name: 'get_logs', tier: 'observe', desc: 'Read bounded logcat lines (default 100, max 1000) with filters.' },
        { name: 'get_crash_logs', tier: 'observe', desc: 'Read bounded Android crash buffer (logcat -b crash).' },
        { name: 'clear_logs', tier: 'interact', desc: 'Clear logcat buffer (logcat -c).' },
        { name: 'get_current_activity', tier: 'observe', desc: 'Get focused window, top activity, and ANR/crash dialog state.' },
        { name: 'get_gfx_info', tier: 'observe', desc: 'Read dumpsys gfxinfo frame count, jank %, and percentiles.' }
      ]
    },
    {
      title: 'Media & Device Settings',
      note: 'Screenshots (540 px inline), MP4 recording & display state',
      tools: [
        { name: 'take_screenshot', tier: 'observe', desc: 'Capture PNG screenshot; downscaled to 540 px wide inline by default.' },
        { name: 'start_screen_recording', tier: 'interact', desc: 'Start MP4 screen recording (default 15 s, max 60 s).' },
        { name: 'stop_screen_recording', tier: 'interact', desc: 'Stop recording and pull MP4 to host logs dir.' },
        { name: 'set_orientation', tier: 'interact', desc: 'Set screen orientation (auto, portrait, landscape, reverse_*).' },
        { name: 'set_dark_mode', tier: 'interact', desc: 'Set Android night/dark mode (yes, no, or auto).' },
        { name: 'set_animation_scale', tier: 'interact', desc: 'Set animation scale (0.0 to 10.0; 1.0 to restore).' }
      ]
    },
    {
      title: 'System, Audit & Admin',
      note: 'Host telemetry, MCP audit log & gated raw ADB',
      tools: [
        { name: 'get_resource_usage', tier: 'observe', desc: 'Get host free RAM and optional per-AVD RAM, CPU, and disk metrics.' },
        { name: 'get_audit_log', tier: 'observe', desc: 'Read recent MCP security audit entries.' },
        { name: 'execute_adb_command', tier: 'admin', desc: 'Run raw ADB args (blocked by default unless enabled in config).' }
      ]
    }
  ];

  const ALL_MCP_TOOLS = MCP_GROUPS.flatMap(g => g.tools.map(t => ({ ...t, group: g.title })));
  const mcpList = document.getElementById('mcpList');
  const mcpSearch = document.getElementById('mcpSearch');
  const mcpCount = document.getElementById('mcpCount');
  let mcpTier = 'all';

  function tierChip(tier) {
    if (tier === 'observe') return '<span class="chip chip-slate">read-only</span>';
    if (tier === 'interact') return '<span class="chip chip-forest">interact</span>';
    return '<span class="chip chip-clay">admin · blocked</span>';
  }

  function bindAccordion(selector, isSingleMode) {
    const items = Array.from(document.querySelectorAll(selector));
    items.forEach(item => {
      item.addEventListener('toggle', () => {
        if (!item.open || !isSingleMode()) return;
        items.forEach(other => {
          if (other !== item) other.open = false;
        });
      });
    });
  }

  function renderMcp() {
    if (!mcpList) return;
    const q = (mcpSearch ? mcpSearch.value : '').trim().toLowerCase();
    const isFiltered = Boolean(q || mcpTier !== 'all');
    let shown = 0;
    const html = [];

    MCP_GROUPS.forEach(g => {
      const matched = g.tools.filter(t => {
        if (mcpTier !== 'all' && t.tier !== mcpTier) return false;
        if (!q) return true;
        return (
          t.name.toLowerCase().includes(q) ||
          t.desc.toLowerCase().includes(q) ||
          g.title.toLowerCase().includes(q)
        );
      });
      if (!matched.length) return;
      shown += matched.length;
      const openAttr = isFiltered || html.length === 0 ? ' open' : '';
      const rows = matched.map(t =>
        `<div class="mcp-item"><span class="mcp-item-name">${t.name}</span><span class="mcp-item-desc">${t.desc}</span>${tierChip(t.tier)}</div>`
      ).join('');
      html.push(
        `<details class="cat-acc"${openAttr}><summary><span class="cat-head"><span class="cat-title">${g.title}</span><span class="cat-count">${matched.length}</span><span class="cat-note">${g.note}</span></span></summary><div class="cat-body">${rows}</div></details>`
      );
    });

    if (mcpCount) mcpCount.textContent = `Showing ${shown} of ${ALL_MCP_TOOLS.length} tools across ${html.length} groups`;
    mcpList.innerHTML = html.length ? `<div class="cat-list">${html.join('')}</div>` : '<p class="caption">No matching MCP tools.</p>';
    bindAccordion('#mcpList .cat-acc', () => !(mcpSearch && mcpSearch.value.trim()) && mcpTier === 'all');
  }

  document.querySelectorAll('#mcpTiers .tier-btn').forEach(btn => {
    btn.addEventListener('click', () => {
      mcpTier = btn.getAttribute('data-tier');
      document.querySelectorAll('#mcpTiers .tier-btn').forEach(b => b.classList.toggle('active', b === btn));
      renderMcp();
    });
  });
  if (mcpSearch) mcpSearch.addEventListener('input', renderMcp);
  if (mcpList) renderMcp();

  /* ---------- Grouped CLI Reference ---------- */
  const CLI_GROUPS = [
    {
      label: 'Setup & Health',
      cls: '',
      rows: [
        ['andromeda doctor', 'Check SDK, ADB, hypervisor (WHPX/HVF/KVM), RAM & AVDs'],
        ['andromeda bootstrap-sdk', 'Zero-Java install of ADB & Emulator (~350 MB)'],
        ['andromeda install-image <api> [flavor]', 'Download default or google_apis_playstore image'],
        ['andromeda init [--data-dir] [--sdk-dir]', 'Save custom paths into andromeda.toml']
      ]
    },
    {
      label: 'Devices & Lifecycle',
      cls: 'is-slate',
      rows: [
        ['andromeda profiles / list', 'List built-in presets or discovered AVDs'],
        ['andromeda create <name> --profile <id>', 'Create a tuned AVD natively (no Java needed)'],
        ['andromeda start <name> [--headless]', 'Launch directly (Enter or Ctrl+C stops cleanly)'],
        ['andromeda daemon up|freeze|down|status <name>', 'Daemon lifecycle, 0 MB Freeze & snapshot cleanup'],
        ['andromeda delete <name>', 'Remove an AVD from disk']
      ]
    },
    {
      label: 'Optimization',
      cls: 'is-sand',
      rows: [
        ['andromeda optimize <name> [--keep-playstore]', 'Disable background Google bloat safely'],
        ['andromeda unoptimize <name>', 'Revert optimization changes back to stock'],
        ['andromeda playstore <on|off> <name>', 'Enable or pause Google Play Store']
      ]
    },
    {
      label: 'Testing & Updates',
      cls: '',
      rows: [
        ['andromeda smoke <name> --apk <p> --pkg <id>', 'Run automated 6-step APK smoke check'],
        ['andromeda bench <name> [--windowed]', 'Benchmark Cold Boot vs. Quickboot Resume'],
        ['andromeda check-update / update [--force]', 'Check and install the latest GitHub release'],
        ['andromeda --version', 'Print installed Andromeda version']
      ]
    }
  ];

  const ALL_CLI_ROWS = CLI_GROUPS.flatMap(g => g.rows.map(([cmd, desc]) => ({ cmd, desc, group: g.label })));
  const cliContainer = document.getElementById('cliContainer');
  const cliSearch = document.getElementById('cliSearch');

  function esc(s) {
    return s.replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
  }

  function renderCli() {
    if (!cliContainer) return;
    const q = (cliSearch ? cliSearch.value : '').trim().toLowerCase();
    const isFiltered = Boolean(q);
    const blocks = [];
    CLI_GROUPS.forEach(g => {
      const matched = g.rows.filter(([cmd, desc]) =>
        !q || cmd.toLowerCase().includes(q) || desc.toLowerCase().includes(q) || g.label.toLowerCase().includes(q)
      );
      if (!matched.length) return;
      const openAttr = isFiltered || blocks.length === 0 ? ' open' : '';
      const trs = matched.map(([cmd, desc]) =>
        `<tr><td><code>${esc(cmd)}</code></td><td>${esc(desc)}</td></tr>`
      ).join('');
      blocks.push(
        `<details class="cat-acc"${openAttr}><summary><span class="cat-head"><span class="cat-title">${g.label}</span><span class="cat-count">${matched.length}</span></span></summary><div class="cat-body"><div class="tbl-wrap"><table><tbody>${trs}</tbody></table></div></div></details>`
      );
    });
    cliContainer.innerHTML = blocks.length ? `<div class="cat-list">${blocks.join('')}</div>` : '<p class="caption">No matching commands.</p>';
    bindAccordion('#cliContainer .cat-acc', () => !(cliSearch && cliSearch.value.trim()));
  }

  if (cliSearch) cliSearch.addEventListener('input', renderCli);
  if (cliContainer) renderCli();

  /* ---------- Apply ?q= query filter on dedicated MCP / CLI pages ---------- */
  const urlQuery = new URLSearchParams(window.location.search).get('q');
  if (urlQuery) {
    if (mcpSearch && mcpList) {
      mcpSearch.value = urlQuery;
      renderMcp();
    }
    if (cliSearch && cliContainer) {
      cliSearch.value = urlQuery;
      renderCli();
    }
  }

  /* ---------- Sidebar Global Search ---------- */
  const sideSearch = document.getElementById('sideSearch');
  const sideResults = document.getElementById('sideResults');

  if (sideSearch && sideResults) {
    const DOC_SECTIONS = [
      { kind: 'section', title: 'Quickstart (CLI & Desktop App)', href: 'quickstart.html', text: 'profiles lean-a16 lean-a15 pixel-a15 install bootstrap-sdk optimize freeze os paths windows macos linux' },
      { kind: 'section', title: 'Benchmarks', href: 'benchmarks.html', text: 'disk ram cpu cold boot pixel_6 lean_a16 pixel_a15 freeze wake -87.9% -78.7% 4.24% 2.43% 4.11 s' },
      { kind: 'section', title: 'MCP Setup (38 tools)', href: 'mcp.html', text: 'antigravity claude desktop cursor agent prompt audit readOnlyHint compact xml 540px' },
      { kind: 'section', title: 'CLI Reference', href: 'cli.html', text: 'doctor create start daemon optimize unoptimize smoke bench update version' },
      { kind: 'section', title: 'Credits', href: 'credits.html', text: 'geervan aditi kishore adtkre contributors github authors' }
    ];

    function runGlobalSearch() {
      const q = sideSearch.value.trim().toLowerCase();
      if (!q) {
        sideResults.hidden = true;
        sideResults.innerHTML = '';
        return;
      }
      const hits = [];
      DOC_SECTIONS.forEach(s => {
        if (s.title.toLowerCase().includes(q) || s.text.includes(q)) {
          hits.push({ kind: 'sec', title: s.title, href: s.href, sub: '' });
        }
      });
      ALL_MCP_TOOLS.forEach(t => {
        if (t.name.toLowerCase().includes(q) || t.desc.toLowerCase().includes(q) || t.group.toLowerCase().includes(q)) {
          hits.push({ kind: 'mcp', title: t.name, href: `mcp.html?q=${encodeURIComponent(t.name)}`, sub: t.group, filter: t.name });
        }
      });
      ALL_CLI_ROWS.forEach(r => {
        if (r.cmd.toLowerCase().includes(q) || r.desc.toLowerCase().includes(q)) {
          hits.push({ kind: 'cli', title: r.cmd, href: `cli.html?q=${encodeURIComponent(r.cmd)}`, sub: r.group, filter: r.cmd });
        }
      });

      const capped = hits.slice(0, 12);
      if (!capped.length) {
        sideResults.innerHTML = '<div class="sr-empty">No matches.</div>';
        sideResults.hidden = false;
        return;
      }

      sideResults.innerHTML = capped.map(h => {
        const cls = h.kind === 'cli' ? ' is-cli' : h.kind === 'mcp' ? ' is-mcp' : '';
        return `<a class="sr-item" href="${h.href}" data-kind="${h.kind}" data-filter="${esc(h.filter || '')}"><span class="sr-kind${cls}">${h.kind}</span><span class="sr-title">${esc(h.title)}</span></a>`;
      }).join('');
      sideResults.hidden = false;

      sideResults.querySelectorAll('.sr-item').forEach(a => {
        a.addEventListener('click', e => {
          const kind = a.getAttribute('data-kind');
          const f = a.getAttribute('data-filter');
          if (kind === 'mcp' && mcpSearch) {
            e.preventDefault();
            mcpTier = 'all';
            document.querySelectorAll('#mcpTiers .tier-btn').forEach(b => b.classList.toggle('active', b.getAttribute('data-tier') === 'all'));
            mcpSearch.value = f;
            renderMcp();
          } else if (kind === 'cli' && cliSearch) {
            e.preventDefault();
            cliSearch.value = f;
            renderCli();
          }
          sideResults.hidden = true;
        });
      });
    }

    sideSearch.addEventListener('input', runGlobalSearch);
    document.addEventListener('click', e => {
      if (!sideSearch.contains(e.target) && !sideResults.contains(e.target)) {
        sideResults.hidden = true;
      }
    });
    document.addEventListener('keydown', e => {
      if ((e.key === '/' && !e.ctrlKey && !e.metaKey && !e.altKey) || ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k')) {
        const tag = (document.activeElement && document.activeElement.tagName) || '';
        if (e.key === '/' && (tag === 'INPUT' || tag === 'TEXTAREA')) return;
        e.preventDefault();
        sideSearch.focus();
        sideSearch.select();
      } else if (e.key === 'Escape') {
        sideResults.hidden = true;
        sideSearch.blur();
      }
    });
  }

  /* ---------- Desktop App Step Accordion (docs.html) ---------- */
  const guiSteps = Array.from(document.querySelectorAll('.gui-step'));
  guiSteps.forEach(step => {
    step.addEventListener('toggle', () => {
      if (!step.open) return;
      guiSteps.forEach(other => {
        if (other !== step) other.open = false;
      });
    });
  });

  /* ---------- Sidebar Scroll Spy (docs.html) ---------- */
  const sideLinks = Array.from(document.querySelectorAll('.side-nav a[href^="#"]'));
  if (sideLinks.length) {
    const secs = sideLinks
      .map(a => document.querySelector(a.getAttribute('href')))
      .filter(Boolean);
    const spy = new IntersectionObserver(entries => {
      const hit = entries.filter(e => e.isIntersecting).sort((a, b) => a.boundingClientRect.top - b.boundingClientRect.top)[0];
      if (!hit) return;
      sideLinks.forEach(a => a.classList.toggle('active', a.getAttribute('href') === '#' + hit.target.id));
    }, { rootMargin: '-90px 0px -65% 0px' });
    secs.forEach(s => spy.observe(s));
  }

  /* ---------- Mobile Hamburger Menu (slide-in drawer) ---------- */
  const navToggle = document.getElementById('navToggle');
  const masthead = document.querySelector('.masthead');
  const desktopNav = document.querySelector('.masthead .nav');
  if (navToggle && masthead && desktopNav) {
    const backdrop = document.createElement('div');
    backdrop.className = 'mobile-backdrop';

    const mobileNav = document.createElement('nav');
    mobileNav.id = 'mobileNav';
    mobileNav.className = 'mobile-nav';
    mobileNav.setAttribute('aria-label', 'Mobile navigation');
    mobileNav.setAttribute('aria-hidden', 'true');

    const head = document.createElement('div');
    head.className = 'mobile-nav-head';
    const headTitle = document.createElement('span');
    headTitle.textContent = 'Andromeda';
    const closeBtn = document.createElement('button');
    closeBtn.type = 'button';
    closeBtn.className = 'mobile-nav-close';
    closeBtn.setAttribute('aria-label', 'Close navigation');
    closeBtn.innerHTML = '<svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><line x1="3.5" y1="3.5" x2="12.5" y2="12.5" /><line x1="12.5" y1="3.5" x2="3.5" y2="12.5" /></svg>';
    head.appendChild(headTitle);
    head.appendChild(closeBtn);
    mobileNav.appendChild(head);

    const homeGhost = masthead.querySelector('.btn-sm-ghost');
    if (homeGhost) {
      const homeLink = document.createElement('a');
      homeLink.href = homeGhost.getAttribute('href') || 'index.html';
      homeLink.textContent = 'Home';
      mobileNav.appendChild(homeLink);
    }

    desktopNav.querySelectorAll('a').forEach(a => {
      const item = document.createElement('a');
      item.href = a.getAttribute('href');
      item.textContent = a.textContent;
      if (a.classList.contains('active')) item.classList.add('active');
      mobileNav.appendChild(item);
    });

    const dlBtn = masthead.querySelector('.btn-sm');
    if (dlBtn) {
      const dlLink = document.createElement('a');
      dlLink.className = 'mobile-nav-dl';
      dlLink.href = dlBtn.getAttribute('href');
      if (dlBtn.hasAttribute('target')) dlLink.setAttribute('target', dlBtn.getAttribute('target'));
      if (dlBtn.hasAttribute('rel')) dlLink.setAttribute('rel', dlBtn.getAttribute('rel'));
      dlLink.textContent = dlBtn.textContent;
      mobileNav.appendChild(dlLink);
    }

    document.body.appendChild(backdrop);
    document.body.appendChild(mobileNav);

    const menuSvg = navToggle.querySelector('svg');
    if (menuSvg) menuSvg.classList.add('icon-menu');
    navToggle.insertAdjacentHTML(
      'beforeend',
      '<svg class="icon-close" width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" aria-hidden="true"><line x1="3.5" y1="3.5" x2="12.5" y2="12.5" /><line x1="12.5" y1="3.5" x2="3.5" y2="12.5" /></svg>'
    );

    let isOpen = false;
    function setMenuOpen(open) {
      isOpen = Boolean(open);
      mobileNav.classList.toggle('is-open', isOpen);
      backdrop.classList.toggle('is-open', isOpen);
      mobileNav.setAttribute('aria-hidden', String(!isOpen));
      navToggle.setAttribute('aria-expanded', String(isOpen));
    }

    function stopScroll(e) {
      if (isOpen) e.preventDefault();
    }

    navToggle.addEventListener('click', e => {
      e.stopPropagation();
      setMenuOpen(!isOpen);
    });
    closeBtn.addEventListener('click', () => setMenuOpen(false));
    backdrop.addEventListener('click', () => setMenuOpen(false));
    backdrop.addEventListener('wheel', stopScroll, { passive: false });
    backdrop.addEventListener('touchmove', stopScroll, { passive: false });
    mobileNav.addEventListener('wheel', stopScroll, { passive: false });
    mobileNav.addEventListener('touchmove', stopScroll, { passive: false });
    mobileNav.addEventListener('click', e => {
      const link = e.target.closest('a');
      if (!link) return;
      if (link.getAttribute('href')?.startsWith('#') || link.pathname === location.pathname || link.getAttribute('target') === '_blank') {
        setMenuOpen(false);
      }
    });

    let touchX = 0;
    let touchY = 0;
    mobileNav.addEventListener('touchstart', e => {
      if (!e.touches.length) return;
      touchX = e.touches[0].clientX;
      touchY = e.touches[0].clientY;
    }, { passive: true });
    mobileNav.addEventListener('touchend', e => {
      if (!isOpen || !e.changedTouches.length) return;
      const dx = e.changedTouches[0].clientX - touchX;
      const dy = Math.abs(e.changedTouches[0].clientY - touchY);
      if (dx > 50 && dx > dy) setMenuOpen(false);
    }, { passive: true });

    document.addEventListener('keydown', e => {
      if (e.key === 'Escape' && isOpen) setMenuOpen(false);
    });
    window.addEventListener('resize', () => {
      if (window.innerWidth > 820 && isOpen) setMenuOpen(false);
    });
  }
})();
