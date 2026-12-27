# QCCOM User Guide

English · [简体中文](USER_GUIDE.zh-CN.md)

- [Feature tour](#feature-tour)
- [QCCOM 3.6.0 quick start](#qccom-360-quick-start)
  - [Two windows and UI performance](#two-windows-and-ui-performance)
  - [Git graph and merge preview](#git-graph-and-merge-preview)
  - [Firmware releases and checks](#firmware-releases-and-checks)
  - [Developer assistant](#developer-assistant)
    - [Chat window and shortcut](#chat-window-and-shortcut)
    - [Ask questions and read replies](#ask-questions-and-read-replies)
    - [Models and data access](#models-and-data-access)
    - [Local tools](#local-tools)
    - [Windows desktop tasks](#windows-desktop-tasks)
  - [Project agent](#project-agent)
    - [Agent workspace](#agent-workspace)
  - [Event timeline and raw recording](#event-timeline-and-raw-recording)
  - [Serial retests and evidence reports](#serial-retests-and-evidence-reports)
  - [Review edits in a temporary copy](#review-edits-in-a-temporary-copy)
  - [Project language services](#project-language-services)
- [The window](#the-window)
  - [Device colors](#device-colors)
- [Serial connection](#serial-connection)
- [Reading the log](#reading-the-log)
- [Sending data](#sending-data)
- [Quick commands](#quick-commands)
- [Terminal mode](#terminal-mode)
  - [Compare terminal snapshots](#compare-terminal-snapshots)
- [TCP, UDP, MQTT and WebSocket](#tcp-udp-mqtt-and-websocket)
- [Bluetooth LE](#bluetooth-le)
- [HTTP API testing](#http-api-testing)
- [Debugging tools](#debugging-tools)
- [Code viewer](#code-viewer)
- [Local history and external changes](#local-history-and-external-changes)
- [Viewers](#viewers)
- [Firmware tools](#firmware-tools)
- [SSH and Telnet](#ssh-and-telnet)
- [Circuits and wiring](#circuits-and-wiring)
- [Toolbox](#toolbox)
- [Embedded tools](#embedded-tools)
- [Terminal panel](#terminal-panel)
- [Git viewer](#git-viewer)
- [Compare and merge](#compare-and-merge)
- [System right-click menu](#system-right-click-menu)
- [Theme](#theme)
- [Language](#language)
- [Community and feedback](#community-and-feedback)
- [Updates](#updates)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Troubleshooting](#troubleshooting)

## Feature tour

Use **Demos** for walkthroughs, **Manual** for shortcuts and troubleshooting, or **Toolbox** to find a tool. The search field covers all three tabs. Try `Backspace` for serial terminal settings or `F1` for search shortcuts.

The **Feature tour** opens the first time you start the main workbench. Under **Demos**, choose one of 25 tasks, including automatic serial recording and syntax colors. Each task has three illustrated steps with tips, for 75 steps in total. Click a step to see its example and tip. In **Serial auto-recording** and **Code colors**, click **Open** to go straight to the relevant setting.

Select **Play GIF** to start the demo. You can pause and resume playback, then replay it once it ends. Use the download icon (**Export GIF**) to save the current task’s demo. The examples use sample data and never connect to a device or send commands.

Skip the tour once to stop it opening automatically. Standalone tools and command-line launches that open a file, project or comparison bypass the tour. To open it again, use the gear at the bottom left, **Settings → About** or **Toolbox**, or press `Ctrl+Shift+P` and search for “Feature tour”.

## QCCOM 3.6.0 quick start

**Check devices without an API key.** Click **AI** in the activity bar or press `Ctrl+Shift+I`, type “Scan my LAN for devices” and press `Ctrl+Enter`. QCCOM runs the query on your computer and shows the results in chat. See [Ask questions and read replies](#ask-questions-and-read-replies).

**Connect a model for the first time**

1. Click **AI** in the activity bar or press `Ctrl+Shift+I`. Click the model name or **Model settings** at the top. Browse providers by category or search by name.
2. For a cloud provider, click **Get API key**. Sign in to the provider’s site, create a key and paste it into QCCOM. QCCOM never reads keys from your browser. For a local model, start the local server first.
3. Enter the model or deployment ID, or click **List models** to choose one. **Test connection** sends a short text request without project data. The provider may charge for it. For the agent, test tool calls as well. Click **Save and return**.
4. Ask “How do I read signal strength from an AT response?” Click the up arrow or press `Ctrl+Enter`. Plain text goes directly to your cloud or local model. To ask about a capture, add **＋ → Recent logs**, review the preview and confirm.

**Model IDs**. Type a model or deployment ID directly on any service. Listing and testing are optional. Each service remembers up to five previous IDs. Switching providers keeps temporary edits while settings stay open. Save and return commits only the selected service.

**Choose a model.** Open **AI → Model settings → Model picks · Ling 3.3** to see recommendations by use case and copy model IDs. Consider DeepSeek V4.1 Flash for daily logs, Claude Sonnet 5.6 for multi-file changes and GPT-6.3 Astra for difficult investigations. The list is editorial guidance, not benchmark results. Aggregator IDs apply to ZenMux and OpenRouter. For local Ling 3.3 deployments, copy `inclusionAI/Ling-3.3-flash` and use the actual deployment ID exposed by your server. Check the service catalog for cloud availability.

In the ZenMux and OpenRouter recommendation list, select **Main**, **Quick** or **Review** before applying a model. Only the selected role changes. **Use main model** clears that role’s override. Review models need tool support. Search “Ling 3.3” to locate the local deployment reference. An ID shown in a public model card can differ from your local server’s model ID.

The ranking follows the selected role. Main prioritizes project work, Quick favors short questions and logs, and Review favors complex investigations. Changing the ranking leaves saved assignments intact. Provider search also checks saved main, quick, review and recent deployment IDs. “Ling 3.3” matches tagged deployments and excludes 3.30.

**Ant Group and other models**. Search for inclusionAI and open **Model library** on ZenMux or OpenRouter to find Ling 3.2 Flash or Air. Check access and pricing with that provider. Under **vLLM / llama.cpp**, open **Model card** for Ling 3.3 Flash or Ring. Run a compatible local server first. Replace the repository name with the actual model ID served. QCCOM does not download model weights.

**Assign models from the service list.** After loading the model list, choose the main, quick or review role and select a deployment. Search for “Ling 3.3” to find matching served IDs. Enter selects a single match. Click an entry when several match. Recommendation numbers apply to matching IDs on the selected aggregator. Check the role and pricing before saving. Temporary timeouts, rate limits and authentication errors preserve previous tool and streaming probe results. Slow requests show elapsed seconds. When a busy service returns a valid delay in seconds, use it to time your next manual retry.

**Automatic model selection**. A single connection works by default. Under advanced settings, optionally enter two more model IDs on the same service. A smaller model can handle short questions. Logs, attached code, proposals and the main project task use the main model. An independent model with tool support can review risks when you enable team investigation. When a request needs review, the preview shows the actual models. Routing runs locally, uses no additional API calls and never switches providers. Model pricing may vary.

**Continue in a project**. Open a project with Git-tracked files and choose **AI → ＋ → Continue in project**. Follow the [project agent walkthrough](#project-agent) to reuse project notes, compare three investigations, choose from nine build and test profiles and approve a live serial query.

**Try an offline check**. Open **AI → ＋ → Local tools → Retest → 28 B sample → Run offline checks** to locate `+CSQ: 27,99` in a captured reply. No port, model or API key is required. Device queries require separate approval. See “Serial retests and evidence reports”.

To investigate a failed reconnect, put the serial log beside the code editor. Right-click the error in the log and select **Trace issue**. Click a line number to inspect the code or a commit ID to see what changed. To resume later, open **AI → ＋ → Local tools → Workspace snapshots** in the activity bar and save a snapshot. All these steps work locally without an API key.

### Two windows and UI performance

- **Half-screen debugging**. Open Serial, middle-click Code in the activity bar and drag the divider. Click ↗ in the side page header to move Code to another window. Closing it puts Code back. As space runs out, the workbench changes split direction, then switches to tabs. Use **⋯** to select another side page. Enlarge the window to restore the split. Use ↑ and ↓ to page through a long activity bar.
- **Settings → Appearance**. Preview Obsidian, Aurora and White porcelain. Under **Interface density**, Simple enlarges controls, Standard keeps everyday spacing, Professional fits more on a half screen and Immersive narrows the activity bar to icons with tooltips. The gear menu also switches density. **Reduce motion** skips transitions on navigation, buttons and switches while retaining focus outlines.
- **Investigate a pause**. Reset the counters in **Settings → General → UI performance**, return to the workspace, repeat the action and reopen the panel. QCCOM keeps up to 3,600 frames locally and pauses sampling in Settings. Hover over a bar for one frame or copy the results. UI measures the main window update. eframe CPU includes rendering and excludes time waiting for vertical sync. P95 and P99 show the time within which 95% and 99% of sampled frames completed. The slow-frame count uses a 60 Hz budget of about 16.67 ms.

### Git graph and merge preview

Use the three buttons at the top of Git. Narrow windows shorten the labels and move more actions under **⋯**.

- **Combine filters**. In history or the branch map, filter by subject, author, path and date range. Try `fix author:"Demo Engineer" path:src/net since:2025-01-01`. Dates include both endpoints in local commit time.
- **Rename in code**. Right-click an identifier in a C/C++ document. Preview all matches and check individual occurrences. Scanning skips comments, strings, preprocessor directives and line continuations. Inspect same-name variables in other scopes. One undo reverses the edit. Limited to the current file, at most 1 MiB and 512 matches.
- **History**. Select a commit to see its changes. Page sideways through crowded graph lanes. **Mainline** highlights the first-parent chain from HEAD. Choose **Follow HEAD** separately to jump to a new HEAD after an external commit.
- **Branch map**. Scroll to zoom, drag to pan or hold Shift while scrolling to move horizontally. Drag the minimap to navigate and click the zoom percentage to reset. Click a node to select it and double-click for details. **Expand graph** hides or restores the lower detail pane.
- **Merge preview**. Select the target commit and open **Merge preview** in its details. Check the merge base with HEAD, whether the target is already included, whether a fast-forward is possible and which paths changed on both sides. Open **File diff** to inspect them. The preview reads committed versions and performs no merge. Overlapping paths indicate risk. Actual conflicts depend on the changes.
- **Firmware release**. Compare versions for a specific board and build configuration, enter test evidence and export results. See “Firmware releases and checks” for the steps.
- **Release checks**. In commit history and the branch map, a check mark means passed, a cross means failed, an empty circle means pending and a dotted circle means multiple builds. No icon means no locally linked artifact. Hover over a single build for its board, configuration, toolchain and digest. Filtering dims unrelated commits while retaining their links. Open the selected commit as B in Firmware release. For multiple builds, choose the target and artifact digest before assessing the result.

### Firmware releases and checks

1. In **Git → Firmware release**, choose baseline **A** and candidate **B** independently. Search branches, tags and commits or paste a full SHA. B follows HEAD by default. A defaults to the latest tag or previous commit. Swap sides, check the common ancestor, inspect commits unique to each side and compare files without switching branches. Shallow clones can have gaps. On a narrow screen, switch between **Release history** and **Check details**.
2. Select a commit and check for the original commit or equivalent patches on either side. Equivalence covers the latest 128 non-merge commits per side. Check for subsequent reverts. Filtering by verification status dims other commits while preserving parent links.
3. Choose **Link artifact** and check the board, configuration and toolchain. Files must be 1 B to 128 MiB. ELF and AXF provide ROM and RAM figures. BIN, HEX and S19 link a digest only. Compare matching configurations. Use **Switch target** to choose a digest when several builds exist. ROM changes are relative to the first parent. A dash means missing data. The working tree snapshot reflects the moment of linking.
4. Under **Record checks**, enter the build ID, link the build log and confirm the commit, toolchain, configuration and local modifications. Record the outcome, evidence and log digest separately for serial replay, MQTT reconnect and hardware checks. Confirm the board ID, observed firmware version and case ID against the physical test log. Changing device details requires another check. Keep the original files separately. QCCOM stores each log’s name, length and SHA-256. Incomplete evidence can leave the overall result pending. Retest results do not automatically populate these manual records.
5. Choose **Export report** and use a TXT or JSON extension. Review the comparison, build sources, evidence gaps and previous runs. Check filenames, board IDs, commit subjects and notes before sharing. This view does not flash hardware. **AI review** prepares a draft without test notes.

### Developer assistant

#### Chat window and shortcut

Click **AI** in the activity bar or press `Ctrl+Shift+I` to show or hide chat. Right-click **AI** or use the chat title bar to change the window layout. Your conversation and draft stay with you.

- **Dock in main window** puts chat on the right, or at the bottom in a narrow window with enough height. Drag the divider to resize. In smaller windows chat fills the workspace. Use the shortcut again to return to the project.
- Use **Expand chat** to read a long reply. Choose **Open in a separate window** to move chat to another monitor. The pin icon opens a separate window with **Keep window on top** enabled so you can use a terminal or another app alongside it. **Unpin** leaves it in a separate window. Choose **Dock in main window** to bring it back.
- Use the back arrow to return from settings or a local tool. Hiding chat pauses an active project task. You can switch layouts while it runs.

#### Ask questions and read replies

**Arrange your workspace.** Try “Open MQTT” or “Show code and serial side by side”. Use **Swap panes**, **Collapse split** or **Restore split** to adjust the result. On a narrow display, QCCOM stacks the panes or offers tabs if height is limited. When chat covers the workspace, opening a page reveals the project. Press `Ctrl+Shift+I` to bring chat back. Page changes do not initiate connections or transmit data.

**Jump to project source.** Open a project in Code and say “Open project file src/main.c:32”. Or list project files and use the code icon in **File actions**, or say “Open row 1 in editor at line 32”. Only supported source and text files up to 2 MiB within the open project are eligible. QCCOM reuses an open tab to preserve edits. Check the listing again after changing projects or replacing a file.

**Start F1 search in chat.** Open a project and try “Search project code for main”, “Search changed files for delay” or “Find symbol init”. Quote spaces and special characters, as in “Search project code for `AT+CSQ?`”. F1 uses your saved filters and unsaved editor buffers. Select a result and press **Enter**.

**Work with your computer.** Try “List recent PDF files in Downloads”, “Open my Downloads folder” or “Show my system information and then check disk space”. Up to five explicit actions run in sequence. File searches list metadata in Desktop, Downloads, Documents or the project. Quote a file name fragment to filter by it. On Windows you can also launch Notepad, Calculator or Paint, list windows, or say “Maximize Notepad”. An ambiguous title leaves the windows unchanged.

After a single folder lookup, try “Only CSV files”, “What about the desktop?”, “Clear filter” or “Open this folder”. Changing folders keeps the filter. Opening the folder never launches a file from the list. Specify the folder again after changing projects. A new question excludes previous attachments and the replies based on them. **Edit again** restores the question and its privacy restrictions.

**Start with a local task.** In an empty conversation, use **Try a local task** to place an editable example in the composer. Nothing runs until you send it. Type “List the largest 5 PDF files in Downloads”, then choose **Filter** to change the order, date range or summary. The total covers all matches found during the bounded search. “Today” uses the local calendar date. “Last 7 days” covers the previous 168 hours. The list shows up to 24 matches.

**Combine filters.** Try “List CSV files on my desktop and PDF files in Downloads” or “Find BIN files in Downloads containing ‘STM32’”. After searching one folder, “Only HEX files” keeps the name filter. “Clear name” and “All types” clear individual filters. Open **＋ → Try a local task** to see the examples again.

**Check development tools.** Ask “Check my development tools” or “Check if Git and CMake are installed”. A position such as `#2` refers to the second entry in the app's PATH. Filter for missing or duplicate commands. QCCOM looks for known candidate filenames without running them or checking versions. Links and inaccessible folders may be skipped. A missing entry does not prove a tool is absent. Restart QCCOM after changing PATH.

**Compare serial ports.** Ask “List my serial ports”, connect or unplug the adapter, then refresh or ask “Which serial port changed?” The latest local snapshot distinguishes new ports, missing ports and changed descriptions. It never opens a port. You can also ask “Is COM37 still present?” or follow up with “COM3”. If one disappearing port matches a new port by a unique description, it may have changed number. The description cannot establish device identity, availability or communication status. No port is switched.

**Tile two windows on Windows.** Ask “Tile Notepad and Calculator side by side”. Make sure both windows are already open and have unique titles. For common app names QCCOM checks which process owns the window. Use a quoted, unique title fragment for a specific document. Both are placed on the display of the first window. If the second window closes while arranging the first, the first may have moved already.

**Pick a window by number.** Ask “List windows” and use **Window actions**. For tiling, choose the left window first and then the right one. You can also say “Focus window 2” or “Snap window 3 right”. The list shows up to 36 windows. Refresh if a title changes or the application restarts. You can open Device Manager or Task Manager by name. Windows manages any permission prompts.

**Keep the request local.** Start a request with “Local only”. Normal local queries work offline. A request that needs a model requires a local service under this restriction. **Stop task** cancels remaining steps. Submitted operations cannot be undone by stopping. Refresh keeps your draft and repeats the actual checks without resending the question. Use **Retry failed checks** to repeat unsuccessful reads. Actions that launch apps or move windows are excluded.

**Investigate a slowdown.** Ask “Why is my computer slow?” With an eligible connection, QCCOM sends only predefined topics such as a slowdown to the model to choose read-only checks. The original request stays on this computer. QCCOM displays the measured results locally and excludes them from automatic follow-ups. Without a model it uses standard resource checks. A sample alone cannot prove the cause. Routine queries and explicit window actions run directly. Builds and file writes still require approval.

**Check this computer.** In regular chat, try “What is my local IP?”, “List my serial ports” or “Show my system information”. These queries work without an API key or a running local model. Results stay on this computer and are excluded from automatic follow-up context. Click **Refresh** to run the query again.

“Scan my LAN for devices” reads the local IPv4 neighbor cache and uses local mDNS to find devices advertising services. Cached devices may have gone offline. Devices that have never communicated with this computer may be missing. Check your router for the complete DHCP lease list. This query covers the current LAN only, with no port probing or custom targets.

**Retry an interruption.** For ordinary chat, **Retry send** resends the original masked request in the same turn. The provider may charge again. Interrupted replies do not become automatic context. If the provider, key, project or masking rules change, the original request cannot be replayed. When fixing a key for the same service and project, review the restored masked question and send it manually. A new draft takes precedence.

**Use a file result.** Ask “List the largest 5 PDF files in Downloads”. Choose **File actions**, or type “Copy path 1” or “Reveal file 2”. Windows selects the file in Explorer. Linux opens its folder. QCCOM never launches the file. Only displayed rows from one directory are eligible. QCCOM keeps the original order and checks file identity before acting. If a file moves or changes, refresh and check the number again. Copied paths are subject to your system clipboard sync settings.

**Check two firmware files.** List BIN files in Downloads, check the row numbers and choose **File actions → Compare #1 and #2** or say “Compare files 1 and 2”. For a longer list, choose **Select two**, pick two rows and click **Compare**. The result counts all differing bytes, including extra data at the end, and shows the first difference as a zero-based offset and both SHA-256 checksums. Ask “SHA256 file 1” to check just one file. Only an explicit check or comparison reads file contents locally, up to 128 MiB per file. Contents stay on the computer.

**Find companion files and verify a checksum.** After listing BIN files, say “Matching HEX for row 1” to keep the exact filename stem. To check a BIN against a trusted reference, enter “Verify SHA-256 for file 1” followed by a space and the 64 hexadecimal digits. The result and measured digest appear below the list.

**Select a serial tab.** Ask “List my serial ports”, plug in one device and say “Switch to the new serial port”. You can also say “Switch to COM3”. Use the COM number when several ports appear. QCCOM checks the port list, preserves existing sessions and selects a tab without starting a connection, changing settings or sending data. Existing reconnection policies remain in effect.

**Review the current log locally.** Try “Summarize current log”, then “Errors only”, “Check decoding” or “Last CSQ”. Choose **Inspect context** to review the suggested row and nearby events. Only the most recent 300 completed rows are checked, up to the first 512 bytes of each decoded line. TX rows do not count as errors or signal samples. Replacement characters and timeout keywords are clues. Signal summaries come from previously received `+CSQ` lines. No AT command is sent. “Signal range” shows the minimum and maximum RSSI indices. An index of 99 counts as unknown. When there are several errors, select **Issue rows** and inspect the first or most recent cases, up to 12 locations. After switching sessions, ask again. Refresh keeps these results local.

**Analyze a saved log.** Ask “List LOG files in Downloads”, check the row number and say “Analyze log 1” or click the magnifier in **File actions**. A LOG or TXT file up to 128 MiB is checked locally for possible errors, timeouts, line numbers and +CSQ range. Unknown samples (99) are counted separately. Dated QCCOM recordings with direction tags include the longest RX/RB gap. Recognized TX lines are excluded from issues. Up to 4096 bytes per line are analyzed. GBK is tried on non-UTF-8 lines. A changed file, cancellation or timeout discards the result.

**Check AT responses.** Try “Check serial AT responses” or ask “AT responses only” after a live log summary. QCCOM recognizes common AT commands and final text rows by direction. It estimates the longest response time for non-overlapping requests and flags AT+CSQ followed by OK without a valid +CSQ line. The same checks apply to saved text with QCCOM date and direction tags. Results only cover the sampled text and cannot establish byte loss.

**Compare two debug sessions.** With two sessions in split view, ask “Compare both logs”. Check RX and TX counts, the latest receive times and possible errors. Use **Filter → Main only** or **Side only** to inspect one pane. You can also ask “Check side log”. Each pane contributes up to 300 completed rows. Time intervals may differ, so a count difference alone cannot establish packet loss. Ask again after swapping panes or reconnecting.

Choose two already open COM tabs for a split view. After reviewing a live log, ask “Timeouts only” to inspect those positions separately.

In split view, recent logs, recent events and project log attachments follow the focused debug pane. Attaching logs manually includes log text. Check the device data in the preview before sending.

**Find earlier answers.** Press **Ctrl+F** in the chat input or select **＋ → Find in conversation**. Type a command, filename or error keyword to highlight matches. Expand a matching excerpt to read the exchange. The newest matches appear first. Search includes quick-model answers and the latest file action on a list. Unsent drafts are excluded. Click **×** to return to chat. Queries stay local and clearing chat clears the history.

Use **Up / Down** to select a match and **Enter** or **Go to message** to jump to the original exchange. This leaves unsent text in place.

**Reading long replies.** Scroll up in chat or a project task to pause automatic scrolling. Select **Jump to latest** to follow the reply again. In a narrow pane, use the down arrow.

**Retry with the main model.** When an ordinary quick-model response is interrupted, choose **Retry with main model** to resend only the original masked question and its eligible context to the same service. The charge may differ. No retry is automatic. The next new question still follows your chosen routing. Each answer shows the actual model when space allows. Hover to see the full source. Closing the assistant cancels pending local steps. Already issued actions cannot be undone.

**Get a second answer.** After a standalone quick-model answer, leave the composer empty and select **Ask main model too**. Only that masked question goes to the main model on the same service. Additional charges may apply. Expand **Quick model answer** to compare. Subsequent follow-ups use the main answer. This option is unavailable for requests with history, attachments or tools.

**Continue an answer.** After a main-model answer, “Continue” and “Expand on step 2” keep that model. New questions still use normal routing. Hover over **QCCOM** above a reply to check the service and model selected for that turn, or see that the result came from this computer. Only the most recent eligible exchange can be included. If the tool probe failed, a project task stays in the editor as a draft.

**Choose how to send one question.** If you have a quick model, choose **＋ → Main for one turn** to use the primary model directly. Choose **Fresh question** to skip the previous exchange while retaining chat history. Manual attachments stay included. Click **×** to reset. Sending restores automatic selection.

**Ask a model**

1. Type your question or use **＋ → Common questions** for serial, MQTT or coding prompts. Use **＋** to add **Recent logs** (up to 18 lines of 360 characters), **Function or selection** (up to 200 lines and 24,000 characters) or **Selected commit** (the commit ID). **Undo attachment** removes the last addition. After editing the draft, remove unwanted text manually. You can also right-click code and choose **Review selection with AI** or use **AI review** in Git to create a local draft.
2. Click the up arrow or press `Ctrl+Enter`. QCCOM masks common secrets and sends ordinary text immediately, including to a cloud model. Project restrictions still apply. Check pasted text before sending. When attaching logs or code or requesting action proposals, review the address, model, attachments and masked text. Choose **Back to editing** to make changes, or **Send to cloud model** or **Send to local model** to approve. The provider may charge for requests and continue processing after you stop streaming.
3. Markdown replies display headings, lists, quotes, tables and code. Select text to copy it, or use the copy icon on a highlighted code block. The copy icon at the top of the reply copies the Markdown source. Choose **＋ → Source** to view the latest reply as text. Very long replies fall back to plain text. Reading a reply never loads links or images.
4. Type a follow-up. When the project, provider, key and model match and permissions allow, a read-only question can include a short excerpt from the last read-only exchange. Plain-text follow-ups go directly to the model with any eligible excerpt. Older messages are for reading only. You can also choose **＋ → Quote last reply**, or use **Check evidence** or **Plan a retest** under **Common questions**. With the editor empty, use **Edit again** to revise the last question. Use **＋ → Clear** to start fresh.

With a project open, a request to inspect or change its code may open a [project task preview](#project-agent). Check the mode and scope before starting. For action proposals in ordinary chat, choose **Preview actions** and authorize local execution separately.

#### Models and data access

- Search for a name like Ling 3.3 and assign a matching saved deployment to a role. In advanced connection settings, select the main, quick or review model before testing text, tools or streaming. Each test contacts just the displayed deployment and may incur charges. Identical provider, address, key and model combinations share results. Unassigned roles use the main model.

- **Get API key** opens the official key console for any of the 30 built-in cloud providers. If a provider does not list models, enter the model or deployment ID shown in its console. If you use iFlytek Spark, paste the HTTP service’s `APIPassword` for the selected model. For a self-hosted endpoint, start your server, select Chat Completions, Responses or Anthropic Messages and enter the API base URL. Remote services require HTTPS. Loopback servers may use HTTP. Changing a custom URL clears its key.
- Each provider has its own settings. Keys stay in memory for the session unless you opt into encrypted storage under your Windows account. To remove a key from QCCOM, select the provider, click **Clear key** and confirm. To invalidate the key, revoke it on the provider’s site as well.
- **Reuse assistant settings**. In **AI → Model settings**, import the circuit assistant’s saved endpoint and model. Enter the key separately. In **Circuit assistant → AI connection settings**, **Get API key** appears for recognized cloud endpoints. To import the active connection instead, choose **Use developer assistant settings**. This includes the current session key. Circuit assistant keeps it in memory only. Alternatively, click **Load key from environment** to read `QCCOM_AI_API_KEY`. Reload the key after changing the circuit assistant’s endpoint or protocol.
- **Local-only projects**. Enable **Only use local models for this project** under **Model settings** to allow new assistant requests and model lists only on loopback. A restricted draft keeps its protection when you switch projects. Use **＋ → Clear** to start fresh. Project restrictions also apply to the circuit assistant. Manage MCP and external programs separately. You can also use **Project data restrictions** to keep code, logs, or all attachments on local models. Check manually pasted text separately.
- Open **＋ → Models and permissions** to review attachments. Chat defaults to read-only. Choose **Suggest code changes only** or **Allow desktop action proposals** if needed. The 96 KiB prompt limit includes action instructions. Under **Additional terms to mask**, enter one term per line for this session. Masking covers common tokens, authorization headers, long device numbers and certificates. Check custom fields yourself. For requests that require confirmation, review the preview again if the project, service or permissions change.
- In **Model settings**, optionally test streaming and tool calls. Each test sends a separate request that may incur charges. The tool probe uses a no-op `qccom_ping` without project data. Verify tool support separately after a successful text test. If streaming fails, QCCOM uses ordinary replies. Questions and code reviews remain available if the tool test fails.

#### Local tools

In regular chat, open **＋ → Local tools**. Issue tracing, snapshots, [retests](#serial-retests-and-evidence-reports) and desktop actions work offline.

- Use **＋ → View recent events** to inspect serial input, or right-click a log line to start [diagnostics](#event-timeline-and-raw-recording).
- Open the MCP entry under **＋ → Local tools** to configure debug session sharing.
- **Trace issues**. Enter an error code, function or MQTT topic and press Enter. With a project open, the search covers recent logs, Git-tracked code and related commits. Click a result to navigate or choose **Add to AI draft**. The log search checks up to 8,192 recent lines or 2 MiB and lists up to 20 matches. A tag containing a commit cannot establish when an issue started.
- **Workspace snapshots**. Name the snapshot and click **Save snapshot**. QCCOM keeps the latest 20. Reopen the same project before restoring its layout, open files, cursor and selected commit. Log navigation requires the original lines to remain in the buffer. Busy serial ports keep their settings. MQTT subscriptions are restored only when offline with the same broker settings. Restore leaves connections and branches alone. Snapshots omit passwords and log contents. Check paths, hostnames and topics before exporting JSON.
- **Desktop actions**. Select a local action such as Git status, an offline Cargo check or test, or a CMake build. Alternatively, click **Preview actions** in a model response. Review the project path, proposed edit or target window for each step and click **Approve once**. Editor changes support undo and follow your autosave preferences. Builds and tests run project code and can write files. Use them only on trusted projects. On Windows you can select an external window to focus, tile left or right, maximize, restore or minimize. Output from the desktop actions page stays local until you explicitly add it to a draft and send it.

#### Switching conversations

On Windows and Linux, use **New chat** to keep your previous messages and unsent draft. Open **Chat** to search saved conversations by title, message or draft, rename them, or delete them with confirmation. Select a title to resume that conversation. Ctrl+F searches the active chat. Switching never replays an action or sends a message.

Up to 16 chats share an 8 MiB budget for paused text. QCCOM will ask you to free space before exceeding the limit. Paused chats stay in memory and are cleared on exit or credential changes. Switch back to the original project to continue a project conversation. Stop active work or wait for it to finish before switching.

#### Windows desktop tasks

**Give an instruction in chat.** Press `Ctrl+Enter` after entering “Type “Hello” in Notepad” or “Click Refresh in the current window”. Use straight double quotes or “ ” around literal text. Try “Inspect the current screen and tell me the version number” with a vision model. No picker is required.

1. **Locate.** The assistant matches up to three windows locally by application and title. “Current window” uses the foreground external window, or the previous eligible window in Z order when QCCOM has focus. Clarify ambiguous targets by typing a title fragment in chat. An explicit open request can start Notepad, Calculator or Paint.
2. **Act.** A unique refresh button, a named navigation tab or simple user-supplied text for a unique empty editor may run automatically. Auto-fill checks emptiness before writing and reads the result back. Avoid simultaneous typing. Unclear, sensitive or overwriting operations stop or require review. Password fields, terminals and unverified controls are restricted.
3. **Observe.** The primary model plans complex tasks using fresh observations. If no change is clear, the assistant reads the window twice more without replaying the click. Expand the action log for details. Chat tasks stop at 32 turns or 10 minutes. Press Esc in the assistant or use Stop to cancel future actions. Already submitted actions cannot be recalled.
4. **Privacy.** Simple local actions work without an API key. Approve sharing the task, target titles, control descriptions and receipts with a remote model. Optionally reuse text access for identical windows for 15 minutes while the assistant stays open. A change to the project, endpoint or key invalidates access. Separate image access allows repeated images of the first target during this task. Hide sensitive content before approving. Image points must map to a single accessible clickable control. Custom canvases can be view-only.

**Manual sequences** remain available from **AI → ＋ → Desktop task**. Select 1–3 restored windows and choose **Inspect controls**. Windows UI Automation lists up to 128 visible controls per window. The following settings apply to the manual page.

- **Without a model**, pick a control and add a click, focus, navigation key or text replacement. Switch windows to add more steps. Review the ordered list and choose **Run listed steps once**. A sequence supports 16 steps. Text replaces the entire field with up to 512 characters on one line. Completed actions cannot be rolled back automatically.
- **With a model**, enter a goal and review the model, endpoint and targets. You can authorize a specific refresh, paging, expand, collapse or tab control for one click. Focus and navigation inside a focused editor can run automatically. Review other clicks and text replacements before approving. QCCOM inspects the controls after each action for up to 16 turns. One correction is allowed for an invalid proposal. Check the window if delivery is uncertain.
- **Image analysis** requires a vision model. Select **Include an image of the first window** and inspect the preview. Clicking the image selects the corresponding control locally. Images are not automatically redacted. Remote models only receive the first image in the first turn. Local models can receive updated target images. Custom canvases may be view-only. Protected windows, terminals and password fields are unsupported.
- **Privacy**. Remote tasks require permission to send the goal, selected titles, controls and step receipts. Text redaction follows your settings. Use a local model or offline steps for restricted work. **Back to chat** keeps the report without automatically adding it to later prompts.
- **Stop** using Esc in the assistant or the stop button. Leaving the task, closing the assistant or changing the project or model stops further actions. Select again if a window is reopened or renamed or the control is gone. Requests already submitted to Windows or the model cannot be recalled.

**Project repair and retests**. The project agent prechecks Rust, C and C++ drafts for syntax errors. At the first verification in a temporary copy you can enable up to two automatic reruns of a failed command. Permission applies only to that task, command, build inputs and tools. Review new draft edits before retesting. Pausing or passing the check revokes permission. Applying edits to the project remains a separate decision.

### Project agent

Choose a model that supports tool calls in **AI → Model settings** and open a project with Git-tracked files. In chat, choose **＋ → Continue in project**. Try “Use the serial log to investigate why MQTT retries drop from 30 seconds to 1 second. Check for counter wraparound, cite the evidence and add a regression test for attempts 256 and 257.” Use **＋ → Include chat draft** to bring in a draft from ordinary chat.

1. In a new task, open **＋ → Task settings**. **Plan only** searches code, inspects symbols and Git changes, and proposes next steps. **Code and verify** can also draft changes across files and request checks. Attach **Recent logs** or **Function or selection** as needed. File tools read from disk, so save any edits you want the agent to see.
2. **Review the request.** Click the up arrow or press `Ctrl+Enter`. Check the project, model, masked text and attachments. Expand **Inspect full request JSON** for details. Cloud requests default to **Send this turn**, or **Send in parallel** for a team. Enabling automatic follow-up requests and approving **Allow consecutive requests** lets future requests include search results, source excerpts and verification output. Additional charges may apply. For local models, click **Start task**. Local requests default to automatic follow-ups. Builds, hardware actions and file writes require separate approval.
3. **Check the plan and results.** Approve each verification separately. QCCOM copies eligible tracked files and all drafts to a temporary directory and runs the exact build or test steps in the preview. Project code can still access local files and the network. Approve only trusted projects. After a failure, the model can use the output to revise the draft and request another check.
4. **Review file changes.** The **File changes** card in chat shows the file count, lines added and removed, and verification status. After the task ends and before writing, click an existing filename to jump to its source. Expand **Show line-by-line diff** to inspect paths and changes. Files are selected by default. Keep the files you want, click **Apply to project**, check the full paths and click **Confirm write**. Unsaved edits to target files block the write. Verify again if you apply a subset.
5. **Undo a write.** On the same card, choose **Undo write → Confirm undo**. QCCOM checks the file contents, restores previous contents and removes files created by the write. If the branch, index or files have changed, inspect the current state first. The agent never automatically commits, pushes or flashes devices.
6. **Switch tasks.** After pausing or finishing, use **＋ → Tasks** to create or switch tasks. The list holds up to five tasks. Closing chat pauses an active task. Previously sent requests may still be billed. Tasks, drafts and undo records stay in memory during this session. Clearing a task or quitting removes its undo records and leaves applied files on disk.

**Switch to analysis.** Pause and say “Inspect `retry.rs`, no edits”. Subsequent requests omit edit, create, verification and hardware tools. Choose **Continue coding** when ready to make changes. Before the first request is sent, returning to edit restores the original goal and subsequent instructions. Oversized requests leave the paused queue and draft intact.

**Propose related edits together.** The agent can propose up to eight replacements against one version of a file. A starting line can disambiguate repeated text. Each original block must match exactly and ranges must be disjoint. Any failure leaves the whole draft unchanged. Later edits preserve your file selections. Pausing prevents late results from overwriting accepted drafts.

**Test a subset before writing.** Tick files in the change card and click **Check selected**. Review the command and paths before running once. Existing unchecked files use their on-disk content. Unchecked new files are absent. Output from this check stays local and separate from model-requested verification. Rerun after changing the selection. Project code runs with your account permissions, so only run trusted projects.

**Resume interrupted members.** Completed reports and selections stay intact. Choose **Resume interrupted** to continue pending read-only checks and preview outstanding requests again. **Skip pending** goes to the coordinator preview with selected reports. Previously sent requests count toward the original budget and may be billed.

The default budget is 12 rounds. Adjust it from 2 to 24 under **＋ → Task settings**. Each task can use up to 32 rounds and 64 tool calls in total, with changes to up to 16 files of 512 KiB each. The agent edits eligible Git-tracked text files and can create source files in directories that already contain tracked files. Temporary copies are limited to 20,000 files and 256 MiB in total.

After planning, choose **Continue coding** to reuse your investigation. You can pause and resume, or add instructions to skip queued calls and preview a revised request. If the new instructions exceed the input or tool limit, or require local processing on a cloud connection, the queue stays paused. Clear those instructions to resume the original task. The agent can search for up to six symbols, error codes or log fragments and rank matches by coverage and rarity. If it pauses after repeated results or consecutive tool failures, add clues before resuming.

#### Agent workspace

Inspect results, handle approvals and review file changes directly in chat. Click a group of successful tool calls to inspect it. In **＋ → Task settings**, enable **Show tool steps** or open **Overview** or **Team investigation**. Use the back arrow to return to regular chat. If a task exists, use the history icon to **Resume last chat**.

**Keep a finding for the next session**

1. In **＋ → Project memory**, create a note under the board and interface category, such as “115200 baud, 8N1, CRLF for AT queries.” You can also extract a summary after finishing a task and before applying files. Check the findings and verification status before saving.
2. Each local project directory has its own notes, including separate Git worktrees. The limit is 64 notes per project and 6 KiB per note body. Notes are stored locally in plain text. Keep secrets out and restrict sensitive notes to local models.
3. Reopen the project, search for notes, select the ones to add to your task draft and review the request. The 16 KiB attachment limit includes selected notes hidden by a filter. Saving or pinning a note never sends it. Deleting a note leaves copies already attached to tasks intact.

**Compare three investigations**

Before previewing a new task, open **＋ → Task settings** and enable **Multi-agent**. Review and authorize the member requests. Three read-only investigators work in parallel using the models shown in the preview. Each has its own conversation. One traces the code, another checks risks and edge cases, and the third designs tests. Each gets up to three rounds and eight tool calls. Additional API charges may apply. Members cannot edit, build or operate hardware. In **Team investigation**, select the finished reports to include, then review the main agent request separately. Clear all selections for an independent assessment.

**Choose a project check**

In **Plan only**, ask “Detect build tools and list missing programs.” Detection checks filenames and the system `PATH` without running scripts. In **Code and verify**, inspect each proposed command before approving a single run or skipping it.

| Detected input | Available checks |
| --- | --- |
| Root `Cargo.toml` | `cargo check --offline` or `cargo test --offline` |
| Root `CMakeLists.txt` | Configure and build with CMake, optionally followed by CTest. CTest fails if it finds no tests. |
| Root makefile or `build.ninja` | `make all` or `ninja all`, requiring an `all` target |
| Python source | Python standard library `unittest discover` |
| Root `package.json` or JavaScript source | Built-in Node.js runner `node --test` with TAP output |
| Root `go.mod` | `go test -mod=readonly ./...` |

Prepare the toolchain and dependencies locally. Detection suggests candidates without checking targets or test availability. The copy can lack untracked inputs, installed modules and build caches. Check for missing dependencies before asking the agent to change code after a failure.

**Bring a live result back to the task**

1. In Code & verify mode, ask “Check the signal response on the physical modem with `AT+CSQ`.” The agent can propose one query from the supported AT list. Review the device and assertion to open a single retest or skip the hardware step.
2. Follow [Serial retests and evidence reports](#serial-retests-and-evidence-reports). Run the offline check again, verify the board, firmware, port and outgoing bytes, and approve this physical write separately. A build approval grants no serial access.
3. Inspect the pass or failure summary before returning it to the task or declining to share it. It may include write acknowledgement, RX count, timing, fault flags, signal values and MQTT match status. Raw bytes, device IDs, MQTT topics and payloads stay local. A pass establishes only that this response matched. Confirm the firmware version and deployment separately.
4. To reuse a manual retest from this project, open **Retest**, expand the latest device result and add its summary to the agent draft. This avoids repeating a physical write.

### Event timeline and raw recording

- Right-click a log line and choose log diagnosis, or choose **AI → ＋ → View recent events**. Local analysis gathers the selected line and up to 12 buffered lines before it and 24 after. Select an event to check its time, byte count and the first 4,096 bytes in HEX. The error-to-reconnect interval relies on keywords. Verify the device state and message IDs separately.
- Trace the relevant code or add a line or event range to a draft. Adding evidence leaves the draft local.
- For complete RX, connect the port and open **AI → ＋ → Local tools → Workspace snapshots → Raw serial recording**. Check the port and choose a new BIN file. This records subsequent incoming bytes for that session without TX, timestamps, line numbers or extra line endings. The text recording and auto-save settings are separate.
- Click **Stop recording**, wait for the file to finish writing and verify the byte count. A reconnect requires a new recording. Treat backlog, write errors and length mismatches as incomplete evidence. Raw BIN files are unredacted.
- **Read the recording index**. Choosing `rx.bin` also creates `rx.bin.jsonl`. Use new filenames and keep both files private. The `start` record identifies the port, session and settings. Each `rx` record maps its `offset` and `len` to a byte range in the BIN. The host records block receipt in UTC microseconds (`utc_us`). Individual bytes have no wire-level timestamps.
- **Check completeness**. Compare `written_bytes` and `sha256` in the `stop` record with the BIN. Treat a missing `stop` after a crash or power loss, a digest or length mismatch, or `complete: false` as incomplete. If the recording queue cannot accept another block (4 MiB or 4,096 entries), raw recording stops and normal serial reception continues. On Windows, `driver` records capture driver warnings. The `overflow_reports` count measures observed reports. It cannot establish how many bytes were lost. A quiet driver cannot rule out loss.
- **Investigate a disconnect**. Look for `gap_start_utc_us`. Reopening the same port name in the same app session may append a `port_reopened` timestamp to the latest index. This neither confirms device identity nor resumes recording. A board can lose power while its USB adapter stays online without a disconnect event.

### Serial retests and evidence reports

**Run offline first**. In **AI → ＋ → Local tools → Retest**, select an AT query and CR or CRLF. Save and load templates to reuse the query, timing, assertions and MQTT settings. Templates omit samples and device authorization. Topics and expected messages may be sensitive.

1. Click **28 B sample** to restore the example template. Alternatively, paste text or HEX, open a raw BIN sample or select lines in the serial log and click **Use selected RX**. This reads primary RX only, excluding TX, system lines and monitor port B. Limit each sample to 64 KiB. Use HEX or BIN to preserve exact line endings and binary data.
2. **Match lines** checks full lines in order, allowing other lines in between. A trailing `*` matches a non-empty suffix. For example, `+CSQ: *` checks that a value was returned. Enter `+CSQ: 27,99` to require those values. **Exact HEX** checks every RX byte, including echo and line endings.
3. Click **Run offline checks**. In the sample, `+CSQ: 27,99\r\n` starts at offset 9 and occupies 13 bytes. Removing these bytes leaves 15 bytes and should fail the original assertion. Passing establishes only that the sample matched.
4. For **Check MQTT message**, enter the exact topic, expected full payload and actual offline message. Before testing hardware, connect MQTT and subscribe to the topic. Each round compares the first matching-topic message observed after write acknowledgement, byte for byte. This test never publishes or subscribes automatically. Timing alone cannot establish which device produced a message. Clear the topic and expected payload to disable this check.

**Retry interval experiment**. In **AI → ＋ → Local tools → Retest**, simulate 300 retries locally. Keep the defaults of 1 s initially and a 30 s cap. Select the 8-bit wrapping counter and jump to **#257**. The interval drops to 1 s. Switch to stopping the counter at the cap to see the interval stay at 30 s from retry 6 onward. This exercise sends no device commands. Verify actual firmware behavior separately.

**Authorize one hardware run**. Use only a physical module known to support the selected AT query. Each round writes real bytes and cannot be rolled back. Only the listed AT queries can run. Sample contents are never executed.

1. Select the connected port. Stop terminal mode, timed or grouped sends, auto replies, scripts, file transfers, bridging and Modbus tasks. Choose 1–10 rounds, a 250–10,000 ms interval and a 500–30,000 ms per-round timeout. Repeat offline checks after editing the template.
2. Enter the device ID and observed firmware version. For build traceability, expand **Link a test case and build artifact** and manually enter the case ID and the artifact’s 64-digit hexadecimal SHA-256 digest. Click **Preview authorization**. Within 30 seconds, verify the port, serial settings, device, TX bytes, assertions, count and timing before clicking **Approve and run**. The operator verifies the board and firmware. Reusing the same COM name does not restore approval.
3. Each round requires a write acknowledgement, matching reply, complete `OK` line and any requested MQTT match. Only a passing round schedules the next one. Errors, timeouts, disconnections, port changes, target changes, closing the assistant or leaving the retest tab stop the run. Use **Stop now** to revoke permission. Unknown writes are never retried automatically. Normal serial capture continues after stopping the test. An overflow of the retest buffer invalidates the result. An observed serial driver error revokes pending approval or stops the active run. Failed rounds retain data already received.

**Share evidence**. Under **Test evidence → Round details**, check timestamps, RX length, assertion offsets and failures. Up to five recent device runs are retained. Choose **Preview report → Export JSON** before quitting. The default summary includes per-round results and RX SHA-256 digests. Enable originals and preview again to include raw RX and MQTT bytes, project paths and board details. Long previews are truncated. Review the exported file before sharing. Clearing records and samples leaves exported files intact.

**Interpret the JSON**. The `passed` field describes the task outcome. A true `query_passed` means the approved hardware query met its assertions. QCCOM cannot independently verify the board or flashed firmware, so `device_verified` remains `false`. Compare `template_sha256` and `offline_rx_sha256` against the template and offline sample. When available, each round includes UTC microsecond timestamps for write acknowledgement, first and last RX and MQTT, plus message digests, `driver_fault` and the number of bytes rejected by the retest buffer (`rejected_bytes`). Include originals to export the manually entered case ID and artifact digest.

### Review edits in a temporary copy

1. In an editable project file, select up to 24,000 characters within 72 KiB and press `Ctrl+I`. Describe the intended change, preview and confirm. Choose **＋ → Restore previous draft** to recover your question.
2. Once a recognized replacement arrives, choose **Preview actions** to open **Code review**. Select individual blocks or discard all. The original text must occur in the selection and match uniquely. If the project, file or draft changed, select the code again and press Ctrl+I.
3. Optionally approve an offline Cargo check or test, or a CMake build, in a temporary copy. It includes Git-tracked files on disk and the proposed target draft, up to 20,000 files and 256 MiB. Other unsaved drafts, untracked dependencies and the original build cache may be absent. Project programs can still access local files and the network. Run trusted projects only. You can stop the task or copy its results.
4. Apply selected changes to the editor. Autosave settings still apply. Press `Ctrl+Z` once to undo. Verify hardware separately.

### Project language services

In a trusted project, right-click the editor and use **Language services** to start or stop the service. Install `clangd` for C/C++, `rust-analyzer` for Rust or `pyright-langserver` for Python and add it to PATH. Services read local project files and drafts. Ordinary source documents up to 2 MiB are eligible. The built-in index remains available when the service is missing.

Use `Ctrl+Space` for completion, `Ctrl+Shift+Space` for signatures, `Shift+F12` for references and `Ctrl+Alt+M` for diagnostics. Select a diagnostic and press `Ctrl+.` for available fixes. Press `Ctrl+Alt+R` for semantic rename. Features vary by server. Preview cross-file edits before applying them to editor drafts. Autosave settings still apply. The language services menu can undo the last cross-file edit as a group.

## The window

The thin **activity bar** on the far left switches between the pages:

| Icon | Page |
|---|---|
| Serial | Serial log and send controls. Connection state appears at the bottom. |
| MQTT, BLE, TCP, SSH | Click a protocol to open its workspace. Right-click to choose where it docks. A dot shows connection or receive activity. |
| AI | Press `Ctrl+Shift+I` to show or hide the **Developer assistant**. Right-click to dock, expand, pop out or pin chat. |
| `</>` | **Code**: browse source code next to the log. |
| Branch | **Git**: branches, commit graph and diffs. |
| Two panes | **Compare**: folder, text, hex, table compare and three-way merge. |
| Toolbox | Search all tools, including UDP, WebSocket, HTTP API, Modbus, CAN and HID. |
| Layout | Arrange panes side by side or vertically, and apply or save a layout. |

The **gear** at the bottom of the activity bar holds everything you need less often: the command palette, settings, keyboard shortcuts, theme, language, update check and About. A **download arrow** appears above it only while an update needs your attention.

Press **Ctrl+Shift+B** to open the toolbox and Esc to return. Click a card to open a page with its own activity icon. Right-click the icon to hide or pin it. You can also drag cards onto the activity bar.

### Independent tool windows

Click the arrow on a card to launch a separate process, or enable **Run Separately** to apply this to all card clicks. Independent windows have separate settings and connections and can remain open after closing the workbench. Right-click the QCCOM logo for a categorized list. The Windows taskbar menu includes serial, MQTT, BLE, TCP, SSH, file comparison and the toolbox.

For a desktop shortcut, append an option to the executable path. Examples include `qccom --serial-window`, `qccom --compare-window`, `qccom --toolbox-window` and `qccom --tool-window=mqtt`. To keep an existing serial connection, put its tab in a side page and click ↗ to pop it out. A second process may find the port busy.

### Command palette

![Command palette](gif/demo-palette.gif)

Press `Ctrl+Shift+P` (or `F1` outside the Code page) and type a few letters of what you want, for example *theme*, *clear* or *shortcut*. Arrow keys move, Enter runs, Esc closes. Every command, theme, language and settings page is listed, and the ones you used recently come first.

### Getting back

- **Back / forward** (`Alt+←` / `Alt+→`, or the mouse's back / forward buttons) work across pages: after *Compare with…* in the code page, opening a tool from the command palette or jumping from a log line, `Alt+←` returns to the file and line you came from. Inside the code page it first walks the editor's own jump history.
- When something takes you to another page, a small **← Back to main.c** chip appears at the bottom left; it disappears once you switch pages yourself.
- **`Ctrl+Tab`** shows the recently used pages, tools, comparisons and files in one list. Keep `Ctrl` held and press `Tab` (`Shift+Tab` goes back) to pick one, release to switch. `Ctrl+PgDn` still cycles the editor tabs.
- After opening several tools, click a tab to switch, drag it to reorder, or middle-click or use × to close it. Use ▾ to select any open tab in a narrow window.

### Side page

![Side page](gif/demo-side.gif)

Any page can sit next to the current one: Debug, Code, Git, Compare, Community, any toolbox tool and the circuit.

- **Open**: middle-click an activity-bar icon, or right-click it → *Open on the right* / *Open at the bottom*. You can also drag the icon or an editor tab to the right or bottom edge of the window; a preview shows where it will land, and dropping in the middle swaps it with the main page. In the command palette, type *side*.
- **Small windows** keep your preferred split direction when possible. If neither direction fits, use the two tabs at the top and the ⋯ menu for other side pages. Enlarge the window to restore the split and divider position. Use ↑ and ↓ to page through a long activity bar.
- **Compact tools** let you open connection settings, scan for BLE devices and use Ctrl+J for commands. Switch between code, files and search in the editor or between history and working tree changes in Git.
- The side page adapts to its width. Click its maximize button or double-click the current tab to use the entire work area. Repeat to restore the same tabs, split direction and divider position.
- **Title bar buttons**: ⇄ swap with the main page, ⬓ move between right and bottom, ↗ pop out into its own window (closing that window puts it back), × close. Several side pages become tabs; middle-click a tab to close it.
- **Size**: drag the divider; double-click it to reset; drag it almost closed to close the side page.
- **Opens by itself when it helps**, only the first time: the serial log after flashing, the simulated port when a circuit is powered, generated circuit code, Compare after *Compare with…* or for a Git conflict. Close one and next time it only shows a hint in the status bar. Nothing pops up while you are typing, and `F11` (focus mode) pauses all of it.
- **Log hints**: a HardFault / assert or `file.c:123` in the log shows a status-bar hint. `file:line` references are underlined; `Ctrl+click` opens the file beside the log. Selecting a line in the code highlights matching log lines.
- **View together**: switch between the same two pages 3 times within 2 minutes and a small hint offers to put them side by side. Accept it and that pair opens side by side from then on (listed in *Settings → Side page*, where you can remove it).
- Open **Layout** on the left or use the layout icon in the status bar. Choose single, side by side, stacked or three areas. The *Serial + MQTT / BLE / TCP / SSH* preset opens the serial log with four protocol tabs in the side pane. Other presets include *Firmware debug*, *Simulation* and *Review*. Save a named layout and star it to make it the project default.
- `Alt+←` restores the arrangement you came from, and `Ctrl+Tab` lists your pairs and layouts.

### Settings

`Ctrl+,` opens the settings page: General, Appearance, Log, Connection, Code Editor, Keyboard Shortcuts and About. The search box at the top filters every option. Press Esc or click × to go back to where you were.

The Debug page has three columns:

- **Left sidebar** (toggle with `Ctrl+B`). Select a device, set its baud rate and connect. **More** shows the RX/TX byte totals for an active connection. Expand it for link details, the 60-second rate graph and display settings.
- **Center**: the top bar (Log / Terminal switch, search, level filter, pause, clear, copy, save, record), the log or terminal itself, and the command bar.
- **Right**: the quick-command panel (`Ctrl+J` shows or hides it).

The status bar shows the current connection and log line count. Use **⋯** for other network connections, protocol details, keyboard shortcuts, encoding and version. Click the line count for statistics.

### Device colors

When debugging several boards, give one board’s COM3 port and MQTT connection the same green marker and name the color “Bench 2”. Each of the eight colors can have a group name. Colors are visual cues only. Grouping devices never broadcasts commands to them.

| Where | How to open Device color | What identifies the target |
|---|---|---|
| Simple Serial | Right-click the port selector or click the palette. In a narrow window, use **More**. | Port name, such as COM3 |
| Full Workbench | Right-click the main connection button or click the palette in the toolbar. | Port name for serial. Broker address, port, TLS and client ID for MQTT. |
| SSH / Telnet | Right-click a saved host or session tab. | Protocol, host and port |
| BLE | Right-click a scan result or the connected device name. | BLE device ID |

The workbench and standalone tools save colors in their own settings. Check the stripe on a list entry or tab before typing. The send field and terminal show a matching outline when they have keyboard focus. Choose **Remove** to clear the current target’s color.

## Serial connection

**Unreadable output after power cycling.** Check the boot and application UART settings. Use **More → Reapply settings** to keep the handle open. On Windows, repeated framing or parity errors or unexpected changes to serial settings trigger a recovery attempt, once per continuous fault with at least ten seconds between attempts. RX overflow is reported separately.

A warning after previously readable output becomes unreadable is advisory. Text alone never changes the baud rate or reopens the port. If necessary, **Reopen port** reconnects and keeps existing logs. Reception pauses during reconnection and the device may reset. Use automatic reconnection if the port disappears. For diagnostics, record in HEX mode and note any error codes.

Debug opens in the SSCOM32-style **Simple Serial** layout. Incoming data fills the top of the window. The port and file controls sit below it, with port settings at the lower left and the send field to their right. Short and narrow windows place settings under **Port settings** and file actions under **More**.

1. Choose the port and set baud rate, data bits, stop bits, parity and flow control. The baud menu also accepts custom rates and offers **⚡ Auto** when the device is already transmitting.
2. Click **Open port** or press **F5**. Enter a command and press **Enter**. Use **HEX send** for byte input, **HEX display** to inspect received bytes, and **Timed send** to repeat at a millisecond interval.
3. **Multi-string send** opens saved command groups. Choose **Full Workbench** to access the full device list, terminal and diagnostics. Click **Simple Serial** to return. Both choices persist across restarts.

If a connected device is unplugged, its port and log remain visible. With automatic reconnect enabled, QCCOM resumes the same session when the device returns.

Choose and connect a second port to show port tabs above the log. Click a tab to switch logs, drag within the tab bar to reorder, or drag a tab to the right or bottom edge to dock its log in a split pane. Right-click a tab to open it in a separate window or manage its connection and log.

While split, use the port picker in the split pane or the device row menu to choose which port appears in each pane.

**Advanced settings** (bottom of the sidebar) cover data bits, parity, stop bits, flow control, DTR / RTS (many ESP32 and Arduino boards use these for reset), auto-reconnect, auto-select of new ports, the font size, the maximum number of lines kept, and the idle frame gap (for binary protocols, it starts a new line after N ms of silence).

Pass an existing device path on the command line when the scanner cannot see it, for example `qccom /dev/pts/3`.

## Reading the log

Background acquisition leaves the serial log intact. FireWater ignores AT result codes such as `+CSQ: 27,99`. To reduce clutter, select **Hide samples in text view only** in the capture channel settings. This option starts off for each session and keeps bare numbers visible. It does not filter HEX, mixed view, recordings, events, triggers or scripts.

Enable **Wrap lines** from the toolbar or log context menu to fit long lines to the pane without changing copied or saved data.

Open the serial plot and select a preset or type a window length of 1–86400 seconds. **Save waveform** writes the current window across all channels as a QCAP session or CSV. Long windows may use downsampling. Start streaming to QREC before a run to keep the original numeric samples. Set a duration in seconds up to 7 days, or use 0 and click the red timer to stop manually. Load a time range from large recordings via the capture analyzer's File menu.

- **Colors.** ANSI escape codes are rendered (16 / 256 / true color), so ESP-IDF, Zephyr and Linux kernel logs look as they would in a terminal. Lines are also colored by level: errors get a red tint and a red left bar, warnings get yellow, and level tags such as `[ERROR]`, `E (123) tag:`, `E/tag:`, `<err>`, `<wrn>` and `[INFO]` are highlighted.
- **Encoding.** UTF-8, GBK / GB2312, ASCII or Latin-1. Changing it re-decodes the whole history.
- **View.** Text, HEX, or Mixed (text with HEX below).
- **Display switches:** timestamp (milliseconds), line numbers, echo of sent data, ANSI colors, level colors, auto scroll.
- **Keywords.** Enter comma-separated words, and each gets its own highlight color.
- **Search** (`Ctrl+F`). All matches are highlighted; Enter and Shift+Enter jump between them. **Matches only** hides every other line.
- **Log filters** count completed RX lines. The WRN counter counts warnings. Clicking WRN also shows errors by default. Click the active tag again or choose All to clear this filter. Other searches and filtering rules still apply.
- **Right-click a tag** or click the edit icon to rename, recolor, reorder, hide or delete tags, or choose “This level only”. The first tag always clears the filter. Choose Apply to save changes or Reset to default followed by Apply to restore the defaults.
- **Add a tag** for a severity including TRC, a keyword such as `timeout`, or a regular expression such as `(?i)timeout|retry`. A line can count toward multiple tags, once per tag. The limit is 16 tags including All.
- **Settings → Log → Customize log filters** can also show the tag bar in simple serial mode. In a narrow window use More → Filter by level. Sessions share definitions and keep independent selections and counts. Tags affect the view and its export. Recording, replies and scripts still receive the original data.
- **Pause** (`Ctrl+P`) freezes the view while data keeps arriving in the background, so nothing is lost.
- **Scrolling** up stops auto scroll. A **Back to latest** button appears to resume it, with the number of lines that arrived meanwhile.
- **Moving fast.** `Alt+wheel` scrolls 10× faster, `PgUp / PgDn` and `Ctrl+Home / End` work when the command bar is not focused, and a middle-click starts auto-scrolling (move the mouse away from the anchor to set the speed, click again to stop). Marks next to the scrollbar show where errors, warnings, search hits and bookmarks are; click one to jump there. `Ctrl+G` jumps to a time such as `12:30` or `12:30:05.250`.
- **Selecting.** Drag to select any text, double-click for a word, triple-click for a whole line. Click the line-number gutter to select whole lines (Shift+click for a range). Dragging past the top or bottom edge scrolls. `Ctrl+C` copies without timestamps by default; turn on *Include timestamps when copying* in Settings → Log, or right-click and pick **Copy with timestamps**.
- **Time delta** (sidebar → More → Display) shows the time since the previous line in front of each line; gaps of a second or more turn yellow.
- **Bookmarks and markers.** `Ctrl+M` inserts a marker line (`Marker 1` with the time), right-click a line to bookmark it (`Ctrl+F2`), and `F2` / `Shift+F2` jump between them.
- **Merged log.** With more than one connection online (for example serial plus TCP), **⋯ → Merged log (all connections)** shows the recent lines of all of them in one window, ordered by time, each with a colored source tag. *Copy all* copies it.
- **Clear** with `Ctrl+L`.

### Serial recording and automatic saving

- **Save** (`Ctrl+S`) writes the current log to a file. **⋯ → Copy entire log** copies it. Use **Record** to choose a file for new log lines, including lines that later scroll out of the display history. If the log is paused, resume before ending a manual recording to include buffered input.
- In **Settings → Log**, turn on **Record when a serial port opens** (off by default) and choose a folder once. You can also right-click the serial log’s record button or the **REC** badge to change the folder or toggle automatic recording. The next successful serial connection or reconnection starts a new file named with the port and local time, such as `uart_COM3_20260601_142503_017.log`. An existing manual recording takes precedence. Disconnecting ends an automatic recording. **Stop recording** ends it for this connection only. Turning the setting off affects future connections.
- In the serial Log view, VT terminal queries do not trigger automatic replies. Switch to Terminal if a console requires these replies. To inspect binary data byte by byte, select HEX before recording.
- Both modes save timestamped UTF-8 log lines in the current text, HEX or mixed format. Under **Settings → Log**, set **Recording file size** (MiB, default 64) and **Recording file duration** (minutes). Either limit starts a new part at the next line. Use `0` to disable a limit. Each part (`capture.log`, `capture_002.log`, …) can be opened or replayed separately. Lines stay intact even if one exceeds the limit. Existing files are preserved. Check free space before a long run. A write failure or a full automatic recording buffer stops the recording and reports an error.

## Sending data

Use **+ Command** to add a button from the current input and HEX setting. In narrow windows, open **More**. The two existing buttons carry over. Click an empty button, enter a name and payload, and save. Click the configured button to send to the active connection. Right-click it to edit or delete it. Text uses the current encoding and line ending. HEX sends the specified bytes. The command draft stays in the input field.

Type in the command bar at the bottom (`Ctrl+K` focuses it) and press **Enter**.

- **↑ / ↓** browse the command history, which is saved.
- **Line ending:** none, LF, CR or CRLF.
- **HEX:** `AA 55 01`, `0xAA,0x55`, and `AA5501` are all accepted.
- **Repeat** sends the same data every N ms until you turn it off.
- **Checksum:** with HEX on, the combo next to it appends a SUM8, XOR, CRC-8, CRC-16 (Modbus / CCITT / XMODEM) or CRC-32 to every frame.
- **Multi-line (¶):** Enter adds a line and `Ctrl+Enter` sends. Send the block at once, or turn on **Per line** to send each line as its own packet with a gap (Settings → Log).
- **AT assistant:** type `AT` and a list of matching commands appears (3GPP, ESP-AT, cellular modules, Bluetooth modules) with a one-line description. `↑` / `↓` choose and `Tab` completes.

Sent text is encoded with the encoding selected in the sidebar.

## Quick commands

The right-hand panel holds groups of one-click commands. Three example groups are included: AT commands, Shell, and HEX samples.

- Click a command card to send it. `Alt+1` … `Alt+9` send the first nine commands in the current group.
- Click **+** to add a group. Double-click a group name to rename it, and right-click it to duplicate or delete it.
- **+ Add command** creates a command. Right-click a command to edit, move or delete it. Each command can be text or HEX and can have its own line ending, or follow the command bar's setting.
- **Send whole group** sends every command in order, with the interval shown next to it.
- **Target connection.** When the serial port and network connections are open together, a command can be pinned to one of them (serial, TCP client / server, UDP, MQTT, WebSocket, BLE) in its editor. By default it goes to the current connection.

Everything is saved automatically.

## Terminal mode

![Terminal mode](gif/demo-terminal.gif)

Choose **More → Terminal** in Simple Serial or **Terminal** in the Full Workbench toolbar. You can also press `` Ctrl+` `` to switch. Click inside the terminal to send keystrokes directly to the device. Each serial port and protocol session remembers its own **Terminal** or **Log** view while QCCOM is running.

- Serial terminals send **BS** (`0x08`) by default. If a switch does not erase a character, try `Ctrl+Backspace` to send **DEL** (`0x7F`) once. If that works, click **Backspace BS** below the classic terminal or above the workbench terminal to switch to **Backspace DEL**. The choice is saved per port. `Ctrl+Backspace` always sends the other byte once.
- Type a few characters at the device prompt without pressing Enter. One Backspace should increase TX by one byte. If TX stays unchanged, check the connection and click inside the terminal. Backspace in the local send box only edits the draft.
- Every key is sent through: Ctrl+C, Tab completion, arrow-key history, Ctrl+R, Ctrl+D, F2–F4, F6–F12, Home / End / PgUp / PgDn. QCCOM handles F1, F5 and `` Ctrl+` ``.
- It supports VT100 / xterm sequences: cursor movement, erase, 16 / 256 / true color, scroll regions and the alternate screen. Full-screen programs such as vi, top, less and menuconfig work and restore the screen when they exit.
- CJK characters take two cells. Box-drawing and block characters are drawn as vectors, so frames line up exactly.
- Drag to select text, which is copied when you release the mouse. `Ctrl+Shift+C` copies and `Ctrl+V` pastes. Right-click to copy the screen, paste or reset.
- The mouse wheel scrolls back through the last 3000 lines. Press any key or click **Back to latest** to return.
- **Sync window size** sends `stty rows R cols C` so programs on the device use the whole window. Run it at a shell prompt.
- The log and the terminal share the same connection, so you can switch at any time without losing data. Quick commands work in terminal mode too.

The terminal always decodes UTF-8, which is what Linux boards use.

### Compare terminal snapshots

In a local, serial, SSH or Telnet terminal, click the bookmark or use the context menu to pin the displayed text. A snapshot captures the selection if present, otherwise the scrollback and current screen. Each snapshot keeps up to 4 MiB of the most recent complete display lines. Incoming data continues while you review the snapshot. Filter input stays local. Click a line to copy it, or copy or save the filtered results. Use serial logging for raw bytes.

1. Before a firmware update, pin the boot output and click **Set as A** (**+ A** in narrow windows). The baseline includes the entire snapshot, even if a filter is active.
2. Return to the live terminal and pin the output after the update, or pin output in another session. This second snapshot is B. Click **Compare A/B**.
3. Choose **Differences only** or **Ignore leading timestamps**. In narrow windows, open **Filters** for these options. Use the arrows to step through changes. If `+CSQ: 27,99` changes to `+CSQ: 7,99`, the view highlights `27` and `7`. **Copy differences** includes the original text and A/B line numbers.

All terminals in one QCCOM process share a single baseline A in memory. It survives a return to live view. Tools launched as separate processes cannot access it. Choose **Clear A** (**× A** in narrow windows) or quit the application to release the baseline.

## TCP, UDP, MQTT and WebSocket

The TCP client can bind to a source IP under **Advanced**. Leave it blank for system routing. The connection log shows the actual local and remote endpoints. To match a script that sends raw ASCII, check the encoding and set the line ending to No line ending.

Open TCP, MQTT or BLE directly from the left navigation. UDP and WebSocket are available in the *Communication* group in **Toolbox** (`Ctrl+Shift+B`). Each connection has its own log, terminal and send controls. Use **Configure** in a split pane to change that connection. Each protocol has a quick-command button and remembers whether its command panel is docked open.

**Several connections at once.** The serial port, TCP, UDP, MQTT, BLE and WebSocket each have their own connection and their own log, terminal, statistics and recording. Connect the serial port, then a TCP server, then MQTT: all of them stay connected and keep logging (and reconnecting) in the background while you look at another one. Open the status bar’s **⋯** menu to switch to another running network connection. In the toolbox list a green dot marks a connected tool and flashes when new data arrives.

| Mode | Settings | Notes |
|---|---|---|
| **TCP client** | host, port, optional source IP under **Advanced** | Connects to a server such as a Wi-Fi module or a test rig. |
| **TCP server** | listen port | Accepts any number of clients. Data you send goes to all of them, and the sidebar shows the client count. Use **Copy address** to give a device the listening address and port. |
| **UDP** | local port, remote host and port | If you leave the remote host empty, replies go to whoever sent the last packet. Broadcast addresses are allowed. Each received datagram becomes a log entry tagged with the sender's address. |
| **MQTT** | broker host, port and TLS. **Advanced** holds client ID, credentials, keep-alive and clean session. | Add subscriptions below **Connect**. Edit the publish topic beside the command bar, choose QoS 0 / 1 / 2 and retain in the QoS menu, and send a payload. Received messages carry their topic. |
| **WebSocket** | URL (`ws://` or `wss://`), text or binary frames, ping interval, extra headers | Each received message is one log entry tagged `txt` or `bin`. What you send goes out as one message. Use the headers box for `Authorization: Bearer …` and similar. |

TLS uses the operating system's certificate store on Windows and the Mozilla root store on Linux.

### MQTT connections and publish presets

- Use Save next to Connections to name a profile. A new name creates a copy. Disconnect before switching. Change each subscription's QoS with Q0, Q1 or Q2. Click × to unsubscribe. Last Will is under Advanced.
- Publish presets store topic, payload, HEX mode, QoS and retain. Check the draft after loading and click Publish to send. Format JSON enables multiline input and disables line-by-line sending. Filter incoming messages by recent topic.
- The workbench and independent tools share the local `mqtt-library.json`. Templates and Will messages are plain text. Keep secrets out of them. On Windows opt in to account-bound encryption to remember a password. Otherwise passwords are session-only, including on Linux. You may need to re-enter a password after upgrading.

## Bluetooth LE

Enable **Minimum RSSI** to filter scan results by received signal strength alongside name and address. At −70 dBm the list includes −70 and −55 dBm, but hides −80 dBm and devices with unknown RSSI.

Open **BLE** from the activity bar and click **Scan**. Nearby devices appear with their name, address, a hint such as *Nordic UART* or the manufacturer, and signal bars with the RSSI. Type in the filter box to narrow the list, or use the filter button to hide devices without a name. Devices not seen for 30 seconds are dimmed. Choose −80, −70 or −60 dBm to set a minimum signal strength quickly. A threshold closer to zero keeps only stronger signals.

Select a device and click **Connect** (or double-click it). After connecting, the sidebar lists its services and characteristics:

- **Notify** switch: subscribe to notifications and indications. Notifiable characteristics outside the standard GAP / GATT services are subscribed automatically. Each notification is one log line tagged with the characteristic, e.g. `[NUS TX] temp=24.1`.
- **Read** button: read the value once. Text is shown as is; short binary values are shown as HEX with the little-endian number, e.g. `[Battery Level R] 57  (87)`.
- **Write target**: choose a characteristic in the **Write target** list or click a row marked **W**; whatever you send from the command bar, quick commands, scripts or auto-replies is written there, split into MTU-sized chunks. The Nordic UART RX characteristic, `FFE1` and `FFF2` are chosen automatically.
- **Write with response** switch: use Write Request (acknowledged) instead of Write Command.

Requirements: Windows 10 or later with Bluetooth turned on; on Linux, BlueZ with the `bluetooth` service running (the binary links `libdbus-1`, which every desktop distribution ships). If Bluetooth is not available, the tab shows why. To try the tab without hardware, start QCCOM with the environment variable `QCCOM_BLE_DEMO=1`; it simulates a few devices, and `QC-Sensor` echoes what you write and sends a reading every second.

## HTTP API testing

![HTTP API request](gif/demo-api.gif)

**HTTP API** in the toolbox is a Postman-style request editor, which is handy for the REST endpoints of ESP32, Linux boards and cloud services. A serial or network connection stays open in the background while you use it.

- Pick the method, type the URL and press **Send** (or `Enter` / `Ctrl+Enter`). The status, time and size appear above the response; JSON is indented and colored (toggle **Format**), and the **Headers** tab lists the response headers. Copy or save the body with the buttons on the right.
- **Params**, **Headers**, **Body** (JSON, form or text) and **Auth** (Bearer token or Basic) tabs. `Content-Type` and `Authorization` are added for you and listed under the header table.
- **Variables**: define `base = http://192.168.4.1` once and write `{{base}}/api/status`. Variables work in the URL, params, headers, body and token. The variables window also has the timeout and *follow redirects* settings.
- **Save** keeps a request in the sidebar list (right-click to rename, duplicate or delete); every request you send is added to **History**.
- **cURL**: paste a curl command (browser dev tools → *Copy as cURL*) into the URL bar to import it, or use **cURL ▾** to copy the current request as curl or start a new one.

Requests to `localhost`, private and link-local addresses never go through the system proxy.

## Debugging tools

![Live plot](gif/demo-plot.gif)

![Plot, highlight rules and the reply panel](screenshot-debug-tools.png)

The rarely used tools live in the **⋯** menu at the top right of the log and in the command palette, so the main window stays clean.

**Plot** (log toolbar **⋯ → Plot**, `Ctrl+Shift+W`). Numbers in the log are drawn as live curves above it. `temp=25.3`, `vbat: 3.71`, `x:1,y:2` and lines of comma-separated numbers are detected automatically; a value that never changes (a version number, an address) is listed but not drawn, so it doesn't flatten the scale. Click a legend chip to show or hide a curve, scroll to zoom the time window, hover to read values, pause the view while data keeps coming, or write your own regex (each group is a curve). Drag the divider to resize.

**Filter & highlight rules** (log toolbar **⋯**, `Ctrl+Shift+H`). Each rule is text or a regex with an action: *Highlight* in a color, *Show only* (rules are OR-ed) or *Hide* (wins over everything). Rules only change what you see; recordings keep every line. Right-click a line → *New auto-reply rule from this line* is the quickest way to start one.

**Protocol framing** (sidebar → More → Display → Protocol framing). For binary protocols: give the header (`AA 55`), a fixed length or a length field (offset, size, endianness, adjustment) and a checksum. Each frame becomes one line in HEX with the header, length and checksum colored, and bad checksums turn red. The status bar’s **⋯** menu shows when framing is on.

### Auto-replies and Rhai scripts

**Auto-reply** (right panel → *Replies*). When a line matches, reply with text or HEX after a delay, show a notification, pause the log, or run a script. The hit count is shown on each rule. Replies are never sent while replaying a log.

In the full workbench, use `Ctrl+J` to open the right panel and select **Scripts**. This [Rhai](https://rhai.rs) example sends AT three times to the current connection. Check the device and the line ending in the command bar before running it.

```rust
for i in 0..3 {
    sendln("AT");
    if wait("OK", 1000) { log(`#${i + 1}: OK`); } else { log(`#${i + 1}: no reply`); }
    sleep(500);
}
```

Functions: `send(text)`, `sendln(text)`, `send_hex("AA 55")`, `wait(text, ms)`, `wait_re(regex, ms)`, `read_line(ms)`, `sleep(ms)`, `now()`, `log(text)`, `clear()`, `dtr(bool)`, `rts(bool)`. `Ctrl+Enter` in the editor runs the script; its entry in the status bar’s **⋯** menu lets you stop it.

`sendln` uses the line ending selected in the command bar. `send` adds none. `wait`, `wait_re` and `read_line` consume lines from the same queue. `clear()` discards unread script input. Call it before sending so a fast reply stays in the queue.

For a signal query, read the `+CSQ` line before waiting for `OK`. Waiting for `OK` first consumes the preceding data. `wait_re` returns the first capture group or the full match if the pattern has no group. Both `wait_re` and `read_line` return an empty string on timeout.

```rust
clear();
sendln("AT+CSQ");
let value = wait_re("[+]CSQ: *([0-9]+,[0-9]+)", 2000);
if value == "" {
    log("CSQ timeout");
} else {
    log(value);
    if !wait("OK", 1000) { log("OK timeout"); }
}
```

### Modbus, file transfers and checksums

**Modbus master** (⋯ menu). Read coils / discrete inputs / holding / input registers and write single or multiple coils and registers. RTU with CRC on serial ports, Modbus TCP on TCP connections. Results are shown as UINT16, INT16, HEX, 32-bit integers or floats (with optional word swap); poll at an interval to watch values change.

**Send file** (⋯ menu). XMODEM (128 / 1K) and YMODEM, for U-Boot's `loadx` / `loady` and most bootloaders. Start the receiver first, or click Send first: the sender waits 60 seconds for it.

**Checksum calculator** (⋯ menu). Every supported checksum for some HEX bytes or text, with the byte order used on the wire.

Right-click a log line and choose **Open with tool → Data converter** or **Checksums**. For a binary frame, switch to HEX first to pass the line’s bytes as hex pairs. Text and mixed views pass the displayed text.

### Log files and replay

**Log files.** *Open log file* shows the latest 16 MiB, up to 100,000 rows or your lower display limit, and skips individual rows over 256 KiB. It does not change the file. *Replay log file* streams the entire file from the start at the original timing, from 0.5× to 10× or as fast as possible. Replay stops with an error on a line over 4 MiB. It updates plots and counts rule matches but does not send replies, run scripts, or write replayed rows into an active recording. You can also drag in a log or run `qccom --open file.log` or `qccom --replay file.log`.

**Statistics** (⋯ menu, or click the line count in the status bar). Bytes and lines received and sent, current / peak / average rate, connection time, lines per level and an error histogram for the last minute.

### Serial signals and monitoring a second port

**Serial port extras** are under **More → Link** while a serial port is connected.

- DTR and RTS toggles and the CTS / DSR / RI / CD input lines, updated live.
- **Reset**: a DTR or RTS pulse, or the ESP32 sequences that reset into the app or into the bootloader. Pick the default with the arrow; right-click for the others.
- **Break** sends a 250 ms break.
- **LAN TCP bridge** opens a TCP port; every client that connects is bridged to the serial port both ways, so a colleague or another tool can use the device remotely.

Right-click a port card to give it an alias (for example *Main board*) or to set it as **port B**. Port B is opened together with the main port and its data is shown in amber with a `B ›` prefix, which is handy for sniffing both directions of a link with two adapters.

**Profiles** (the button next to the logo) save the connection settings, quick commands, rules, replies and scripts under a name and switch between them in one click.

**More windows.** *New window* (`Ctrl+Shift+N`) starts another QCCOM window with its own settings, so you can watch two devices side by side.

**Time between two keywords** (⋯ menu). Enter a start and an end keyword (or regex), for example `boot:` and `WiFi connected`; every start up to the next end is one measurement, using the log timestamps. You get the count, min, max and average, and each run with outliers marked. *Copy results* copies a table.

**Port in use.** When a serial port can't be opened because another program holds it, the error names the program and its PID (on Windows, the running serial tools that may hold it).

**Plug history.** Right-click a port → *Plug history…* lists every time a USB serial device was plugged in or out, with its VID:PID.

**No sleep while working.** While any connection is open or a recording runs, QCCOM keeps the computer from going to sleep (the screen can still turn off).

### Share a debug session over MCP

1. Select the serial session to share. In the log toolbar choose **⋯ → AI connection · MCP → Enable read-only connection**. Copy the client JSON or Codex TOML configuration. Keep its session token out of public repositories, posts and screenshots.
2. Load the configuration in the client, reconnect and call `session_info` to check the project, port and permissions. Switching workbench tabs leaves the original session shared.
3. Under **Session permissions**, control capture and device actions, read-only circuit access, and building and flashing separately. Enable circuit access to call `circuit_inspect`. Closing the dialog leaves sharing active. Click **Disconnect session** to end it.

## Code viewer

The context pane opens by default and previews the symbol under the caret. Pin a definition to keep it visible or close the pane with ×. The editor remembers its visibility and height. Use the context button in the toolbar to reopen it.

Type two identifier characters to see suggestions from nearby code and language keywords. Indexed C/C++ symbols also appear when available. Select with the arrow keys, accept with Tab, or dismiss with Esc. Ctrl-click a function to go to its definition and use Alt+Left to return. Multiple implementations open a picker.

![Code completion and cross-file navigation](gif/demo-editor-navigation.gif)

![Macro hover and go to definition](gif/demo-code.gif)

Click `</>` in the activity bar, then **Open folder** to open your firmware project (or start QCCOM with a folder: `qccom ~/fw`). QCCOM remembers it, along with your open tabs.

- **Explorer** (`Ctrl+Shift+E`): the file tree with Git status colors (M modified, U untracked), a filter box, refresh and collapse-all. Symbol indexing and search skip folders such as `.git`, `node_modules`, `target` and `dist`.
- **Explorer actions**: right-click a file or folder to copy, cut, paste, search in the folder, create a file (you can type `drv/spi.c` to create folders on the way), create a folder, rename or delete it. Right-click empty space to paste or create at the root. Right-click the folder button at the top for recent projects.
- **Copy, paste and move files**: `Ctrl+click` and `Shift+click` select several items; `Ctrl+C` / `Ctrl+X` / `Ctrl+V` copy, cut and paste while the tree has focus. Copied files also go to the system clipboard, so they paste straight into Windows Explorer or your file manager, and files copied there paste into the tree. Drag items onto a folder to move them (hold `Ctrl` to copy). Files dragged in from outside are copied into the folder under the pointer (hold `Shift` to move); a folder dropped on an empty code page opens as the project. A name that already exists gets ` - copy` instead of being overwritten, and moves create a local-history checkpoint first.
- **Tabs**: `Ctrl+PgDn` switches tabs and `Ctrl+W` closes one. Middle-click also closes a tab. Drag tabs to reorder them. Right-click a tab to close others, close to the right, close saved tabs, split right, copy the path or reveal it in the file manager.
- **Split editor** (`Ctrl+\`, or the button on the right of the breadcrumb bar): two files side by side; drag the divider to resize.

### Code colors and highlighting

- **Highlighting** covers 20 groups including C / C++, Rust, Python, Lua, Rhai, JavaScript / TypeScript, Go, Java / Kotlin, shell, assembly, Verilog / SystemVerilog, VHDL, Device Tree, linker scripts, Kconfig, Makefile / CMake, JSON, XML, INI / TOML / YAML and Markdown.
- To change **syntax colors**, open **Settings → Code Editor → Code colors** and select **All languages** or one language group. Click a shortcut or a token in the preview. All matching tokens are underlined. Use the picker or type six hex digits such as `#5BC0EB`. **Reset item** restores one color. **Reset language colors** removes the group’s overrides. Unchanged items inherit global colors. Light and dark settings are separate.
- **Identifier colors** distinguish variables, function parameters, function definitions, function calls, method calls and member fields. In the C/C++ sample, click `value`, `limit`, `report`, `printf`, `read` or `ready` to try each one. QCCOM uses syntax patterns for C/C++, Rust, Python, JavaScript/TypeScript, Go, Java/Kotlin, Lua and Rhai. It does not run a compiler to resolve names. Macros and incomplete code can lead to different classifications. JSON and XML properties have a separate color.
### F1 search and project-wide replacement

- **Find files and text** (`F1` in Code) searches paths and text together, including unsaved edits. Enter `src/main.c:42` and select a file to jump to line 42. Use ↑ / ↓ to select, Tab to switch groups, Enter to open and Esc to return. Without a project it searches open files.
- **Symbols → Exact symbol**. Enter `uart_init` in F1 and enable exact matching to exclude `UART_Init` and `uart_init_dma`. Names must match in full, including case. Combine with include, exclude, open files only and changed only. Check the result source to distinguish language server results from the built-in search. To find usages, place the cursor on the symbol and choose **References at cursor**.
- **Search preview**. Press F1 and hover or use the arrow keys to preview surrounding lines, including unsaved text. Click the preview to open the result or hide it to see more hits.
- **Include / exclude** accepts lists separated by commas or semicolons. Try `src/**, *.h` for includes and `Drivers/, tests/, *.log` for exclusions. Right-click a result to exclude a file, directory or extension, or search only that directory. Remember scope for one project and use Reset to clear it. Build outputs and ignored paths are skipped by default except for open files. Explicit exclusions still apply to open files. Right-click a result to copy the project-relative path, or the file path when no project is open.
- **Changed only** searches files with Git changes and unsaved edits. Combine it with open files only. Aa, ab and .* control case, whole words and regex for text matches. Queries and temporary switches are not saved with the project.
- **Reopen and share**. Use `Ctrl+Shift+T` repeatedly to reopen up to 32 recently closed files in this project. Reopening reads the current file from disk. It cannot recover discarded edits. Right-click a tab to copy the relative path with or without a line number.
- **Quick open** (`Ctrl+P`): type part of a file name. You can also prefix the query:
  - `#` searches symbols across the workspace (`Ctrl+T`).
  - `@` lists the symbols in the current file (`Ctrl+Shift+O`).
  - `:` goes to a line (`Ctrl+G`).
- **Search everywhere** (`Ctrl+Shift+F`): full-text search across the project with match case, whole word and regular expression options. It searches as you type, on all CPU cores, with file contents cached in memory, so results start appearing at once even in large vendor trees (unsaved edits in open files are searched too). Click a result to jump to it.
- **Search scope**: the line under the options shows what is searched (*Whole project · .gitignore applied*); click it for quick toggles (*C/H only*, *No vendor libs*, *No build output*, *.gitignore*, *Open files only*) and *Include* / *Exclude* boxes that take `.gitignore`-style patterns such as `*.c, src/` or `Drivers/, !main.c`. Right-click a file in the results to exclude it, its folder or its file type, or to search only that folder; right-click a folder in the explorer → *Search in this folder*. When the scope is narrowed the line turns blue with a × to reset it. The scope is remembered per project. Open the replace row to replace across the project: every result shows a preview, and **Replace all** asks for a second click. Open files are changed in the editor (undoable), the rest are written to disk keeping their encoding.
- **Find and replace in file** (`Ctrl+F` / `Ctrl+H`): match case, whole word and regular expressions (`$1` refers to a group). The bar shows the count and a preview of the current replacement. `Enter` replaces the current match and `Ctrl+Enter` replaces all, which `Ctrl+Z` undoes in one step.
### C and C++ code navigation

- **C / C++ navigation**: hover an identifier to see its definition. Hovering a macro shows the `#define`, the full expansion and the computed value (for example `BRR_VALUE` → `((72 * 1000 * 1000) / 115200)` → `0x271 (625)`). Hovering an enum constant shows its value. `Ctrl+click` or `F12` goes to the definition, `Shift+F12` finds references, and `Alt+←` / `Alt+→` go back and forward.
- **clangd (optional)**: if [clangd](https://clangd.llvm.org/) is installed (on PATH, or in the default LLVM folder on Windows) and the project has a `compile_commands.json` in its root or `build/`, Go to Definition uses clangd. It tells apart static functions with the same name, local variables and struct members. The status bar shows `· clangd`. Without it QCCOM falls back to its built-in index; nothing to configure. You can turn it off or set the clangd path in Settings → Code Editor.
- `Ctrl+=` and `Ctrl+-` change the font size. A minimap is on the right.

### Editing

Files are editable; `Ctrl+S` saves, and a dot on the tab marks unsaved changes. The editor works like VS Code:

- **Undo / redo**: `Ctrl+Z` / `Ctrl+Y` (or `Ctrl+Shift+Z`). Continuous typing is one undo step.
- **Multiple cursors**: `Alt+click` adds a cursor. `Ctrl+D` adds the next occurrence of the word, `Ctrl+Shift+L` selects all of them, and `Ctrl+Alt+↑/↓` adds a cursor on the line above or below. `Esc` goes back to one cursor.
- **Column selection**: `Alt+Shift+drag` or middle-button drag.
- **Brackets**: brackets and quotes close automatically, and typing a bracket with text selected wraps it. The matching bracket is outlined; `Ctrl+Shift+\` jumps to it.
- **Indentation**: Enter keeps the indentation and opens a block after `{`. `Tab` / `Shift+Tab` indent and outdent. Indent guides highlight the current block.
- **Folding**: click the arrow next to a line number, or `Ctrl+Shift+[` / `Ctrl+Shift+]`. `Ctrl+K Ctrl+0` folds everything and `Ctrl+K Ctrl+J` unfolds everything. Works for `{}`, `#if/#endif` and multi-line comments.
- **Lines**: `Ctrl+/` toggles comments, `Alt+↑/↓` moves lines, `Shift+Alt+↑/↓` copies them, `Ctrl+Shift+K` deletes them, `Ctrl+L` selects the line, and `Ctrl+Enter` / `Ctrl+Shift+Enter` insert a line below / above.
- **More**: the word under the cursor is highlighted everywhere; the enclosing function and blocks stay pinned at the top while you scroll; holding `Ctrl` underlines identifiers you can jump to.

### Wrap, whitespace, encodings and formatting

- **Word wrap**: `Alt+Z` (or *Toggle word wrap* in the palette). Long lines break at spaces and punctuation; typing, cursor movement and selection work on the wrapped rows.
- **Whitespace**: *Show / hide whitespace* draws tabs as arrows and spaces as dots, marks trailing spaces in red, mixed tab / space indentation in amber and full-width or non-breaking spaces in a box. *Trim trailing whitespace* cleans the file.
- **Encoding and line endings**: the status bar shows `UTF-8`, `UTF-8 BOM` or `GBK` and `LF` / `CRLF`; click either to convert and save. QCCOM never converts files on its own: GBK files open and save as GBK. When a project mixes GBK and UTF-8, a bar appears once with *Convert all to UTF-8…*; the window lists the GBK files (all ticked), adds a BOM by default (Keil needs it) and creates a checkpoint first, so one click on the checkpoint undoes it. The same is in the palette as *Convert whole project from GBK to UTF-8*.
- **Format code** from the editor context menu or use `Shift+Alt+F`. For C/C++, use the project style and local clang-format when available. Otherwise only indentation is adjusted. Choose two spaces, four spaces or tabs, format one selection or trim trailing whitespace. Undo a manual edit once with `Ctrl+Z`. Format on save still requires a clang-format configuration and tool.
- **Other languages**. In the JSON source view, format the document or a complete selected value without changing key order, duplicate keys or number spelling. Rust and Go require rustfmt and gofmt on PATH and format whole files. Formatting is limited to 8 MiB with a six-second external tool timeout. Stale results are discarded.
- **SDK keywords**. In Settings → Code Editor, choose presets such as `HAL_*`, `GPIO_*`, `lv_*`, `ESP_*` or enter an identifier. Exact names take precedence over the longest prefix. Matching is case sensitive. Enable TODO and FIXME in comments separately. Up to 64 rules are supported, with separate light and dark colors.
- **From logs to a Git change**. With a project open, Ctrl-click a reference such as `uart.c:42` or `uart.c(42,7)` in a serial log. Choose a path if several files match. Click the inline blame annotation or choose Show commit diff for this line from the editor context menu. The active branch stays unchanged.
- **Edited here and outside**: when a file you have unsaved edits in is changed by another program, the bar offers *Merge…*: a three-way merge of the last saved version, your edits and the external version, so neither side is lost.

### Register preview

When the project names its chip (Keil `.uvprojx`, IAR `.ewp`, CubeMX `.ioc`, STM32CubeIDE `.cproject`, ESP-IDF `sdkconfig`, PlatformIO `platformio.ini`) QCCOM finds the matching SVD file by itself (in the project, the Keil / IAR / STM32Cube pack folders and `~/STMicroelectronics`). The chip shows in the status bar. Then:

- Hover `USART1->CR1` or a macro such as `USART_CR1_UE` to see the address, reset value and bit fields. Hover a number in an assignment (`USART1->CR1 = 0x200C;`) to see it split into fields with their names.
- Click the chip in the status bar (or *Register panel (SVD)* in the palette) for a floating panel: registers used in the current file or all peripherals, type a value and tick bits to build one, copy the value or the C statement. The *Dump compare* tab takes two register dumps pasted from logs (`CR1=0x200C`, `0x40013800: 0x200C`, `USART1->CR1 = …`) and lists the bits that changed.
- In the log, right-click a line → *Decode register values via SVD*.
A manually loaded SVD in the toolbox takes precedence.

### Project folder

The Code page, the Git page, the terminal panel and the TFTP / HTTP servers share one project folder. Open it from the folder button, the Git page or the command palette (*Open project folder*). Each project remembers its open tabs, cursor positions and bookmarks, so switching back puts you where you were.

### Navigating

In C, C++ and Rust, **F12** and the Context pane resolve local variables and parameters within their scope. When another editor saves a project file, QCCOM refreshes the preview and jump locations in the background.

| Keys | Action |
|---|---|
| Alt+← / Alt+→, mouse back / forward | Back / forward |
| Ctrl+Alt+- (or `<` in quick open) | Navigation history |
| Ctrl+Q | Last edit location |
| Alt+O | Switch header / source |
| Ctrl+Alt+] | Matching `#if` / `#else` / `#endif` |
| Alt+PageUp / Alt+PageDown | Previous / next function |
| Ctrl+F12 | Go to declaration |
| Ctrl+K F12 | Open the definition to the side |

**Highlights**: `F8` marks the word under the cursor; press it on another word for the next of 8 colors, or again on the same word to change its color. `Shift+F8` removes one, `Ctrl+Shift+F8` clears all, `F3` / `Shift+F3` jump between marked words. Marks also show on the scrollbar.

**Conditional shading** follows includes in source order, including unsaved changes in open headers. QCCOM reads the source file's include directories, macro definitions, undefinitions and forced includes from a `compile_commands.json` in the project root or a standard build directory. For MounRiver Studio / Eclipse CDT sources without a matching database entry, the editor reads the owning project’s `.cproject` compiler options and `.project` linked folders. If build configurations disagree, use a compilation database for the selected target. Presence checks treat ordinary macros without a visible definition as undefined. A macro defined as zero still satisfies `#ifdef`. Unknown expressions and conditionally defined macros can remain indeterminate. Add manual definitions in Settings → Code Editor → *Extra macros*.

**Word completion** opens after two characters. Use the arrow keys to select, Tab to accept and Esc to dismiss. JSON suggests document keys and literals. Rust and C/C++ also suggest project symbols from the corresponding language. Enabling Explorer integration adds QCCOM to Open with for embedded sources, board configurations, device trees and linker scripts.

### Code generation and macro actions

Right-click in the editor for **Code generation**, **Edit** and **Key macros**. The default actions:

| Keys | Action |
|---|---|
| Ctrl+Alt+I | Wrap the selection in `#ifdef` (asks for the macro) |
| Ctrl+Alt+P | printf the variable under the cursor; the format follows its type |
| Ctrl+Alt+D | Doxygen comment for the function (also `/**` + Enter) |
| Ctrl+Alt+H | File header |
| Ctrl+Shift+Alt+P | Remove every debug print inserted by QCCOM |
| Ctrl+Shift+/ | Toggle block comment |
| Ctrl+Alt+/ | Wrap in `#if 0` / unwrap |
| Ctrl+Alt+U | Cycle naming style (snake / camel / Pascal / UPPER) |

Also in the menu: `#if / #else` wrap, hex dump, include guard + `extern "C"`, TODO, separator, enum → `switch`, add declaration to the header / stub to the source, and align on `=` or `,`.

Edit the actions in Settings → Code Editor → *Code generation*: name, where the result goes (replace selection, at cursor, line below / above, above the function, top of file, whole file) and the template. Variables: `${SELECTION}` `${WORD}` `${FUNC}` `${FILE}` `${GUARD}` `${DATE}` `${TIME}` `${YEAR}` `${AUTHOR}` `${COPYRIGHT}` `${PRINT}` `${FMT}` `${ARG}` `${PARAMS}` `${RETURN}` `${MARK}` `${INPUT:Label}` `${CURSOR}`. Set your name, copyright line and print function (`printf`, `rt_kprintf`, `SEGGER_RTT_printf(0, `…) in the same section. A line whose variable is empty is dropped.

**Key recording**: `Shift+Alt+R` starts and stops recording, `Shift+Alt+P` plays it back. *Save as macro* in the right-click menu keeps it under a name.

### Context window, call hierarchy and bookmarks

These follow Source Insight and help when reading an unfamiliar project.

- **Context window** (`Ctrl+Shift+Y`, or the button on the right of the breadcrumb bar): shows the definition of the function, macro or type under the cursor below the editor, including the comment above it. Click the file name to jump there. Drag its edge to resize it.
- **Call hierarchy** (`Ctrl+Shift+R`): shows which functions the current function **calls** and which functions it is **called by**, expandable level by level. Click an entry to jump to it. The pin keeps the current function while you move around.
- **Bookmarks**: `Ctrl+F2` toggles a bookmark on the current line (or click left of the line number). `F2` / `Shift+F2` go to the next / previous one. The Outline panel lists the bookmarks of all open files at the top.
- When project symbols are available, the editor uses them to identify functions, macros, types, enum constants and globals. Custom SDK keyword rules take priority.

### Saving, Git line markers and inline blame

- **Automatic refresh** updates the file tree after edits, additions, renames and deletions in another editor, the file manager or a local shell. Symbols and F1 search update after background indexing. Returning to QCCOM rechecks open files and keeps expanded directories open.
- **External edits** reload automatically for clean files. If both versions changed, saving pauses. Compare the versions, use a three-way merge, reload the disk version or keep your edits for a later save.
- **Missing files** stay open. If a file returns at its original path QCCOM checks it again. To recreate a text file, choose **Restore at original path**. This never replaces a file that has reappeared.
- **Saving**. Turn on **Auto save** in Settings → Code Editor to save one second after you stop typing. Unsaved files are backed up every few seconds, and after a crash QCCOM offers to restore them.
- **Git**: colored bars left of the code mark added (green), modified (blue) and deleted (red) lines compared with the last commit. The end of the current line shows who last changed it, when and why (turn off in settings).

![Context window and call hierarchy](screenshot-insight.png)

## Local history and external changes

QCCOM keeps every version of the files in the open project, on your computer only (Settings → Code Editor → *Local history*: 30 days and 10 GB by default, files over 20 MB skipped). Folders and files excluded by the project's `.gitignore` are skipped too; when `.gitignore` doesn't exclude build outputs yet, a bar offers to add rules for Keil, IAR, GCC, CMake, ESP-IDF, PlatformIO and Zephyr (`.bin` / `.hex` are not excluded by default).

- **External changes**: when another program (an AI tool, Keil, a script…) changes project files, the file tree marks them and a bar says how many files and lines changed. *Review* opens a list grouped into rounds; click a file to compare it with the version before the change and revert block by block, or keep / revert a whole round or everything. *Keep all* creates a checkpoint. Sensitive files (linker scripts, startup and clock files, partition tables, device trees, build files, vendor library folders; editable in settings) are highlighted, files whose only change is whitespace can be hidden, and a file whose encoding or line endings were changed gets *Restore encoding*. Programs listed under *Programs not to flag* are still versioned but not listed.
- **File history**: right-click a file → *Local history…*. Every save and external change is a version; click to compare with now or with the previous version, and restore with one click.
- **Checkpoints**: *New checkpoint* (with an optional note) captures the whole project. *Go back here* restores the project to that point, saving the current state first, so going back can itself be undone. `.git` is never touched. The timeline shows checkpoints, rounds of external changes and deleted files, which can be restored.
- **Flash marks**: running the *Flash* task inserts a line `Flash · checkpoint #12` into the serial log, so later you know which code produced that log.

## Viewers

Some files open in a viewer instead of the text editor; the button in the breadcrumb bar switches between the viewer and the text.

- **Images** (PNG, JPEG, BMP, GIF, ICO, WebP, TGA): zoom with the wheel, pan by dragging, a pixel grid at high zoom and the color under the cursor in hex and RGB565 (click to copy). GIFs play, with pause and frame stepping. *More* copies the current frame, or all frames of a GIF, as a C array (RGB565, RGB888, ARGB8888 or 1-bit mono), exports a frame as PNG, or compares with another image (or drop a second image on the first): side by side, overlay with a slider, or a difference map with the count of changed pixels.
- **Raw pixels**: `.rgb565`, `.raw`, `.gray` and HEX dumps (*View as pixels* in the hex viewer) are shown as an image in RGB565 / RGB888 / gray / mono with a width you choose; the width is guessed from common LCD sizes. You can also paste HEX bytes from a log.
- **Markdown**: a rendered preview with an outline, images (GIFs animate), code highlighting, tables and links to other project files. The button cycles *Preview → Split → Source*; in split view the preview follows the editor as you scroll and type. Drag to select text and press `Ctrl+C`; code blocks show a *Copy* button on hover, and right-click copies all the text or the Markdown source.
- **JSON / YAML / TOML**: *Tree* shows a collapsible tree with a filter; click a node to jump to its line. Syntax errors are reported with the line number.
- **CSV / TSV**: a table that stays fast with hundreds of thousands of rows (files up to 64 MB). Click up to four numeric column headers to plot them, with min / max / average.

## Firmware tools

- **Map, ELF, HEX and BIN files** open in a viewer instead of as text. A Map file shows how full each memory region is, with tables of symbols, object files and output sections that you can sort and filter. An ELF file shows code / data / bss sizes, sections, symbols and segments. HEX, BIN and S-record files show a hex grid: click a byte to see it as u8 to u64, signed, float, little or big endian; drag to select and `Ctrl+C` to copy; type an address to jump; export a HEX file as BIN. The pill on the right of the breadcrumb bar switches back to the raw text.
- **Compare files**: right-click a tab → *Compare with…*, or right-click a file in the explorer → *Select as left side for compare*, then *Compare with "…"* on the other one. The comparison opens on the Compare page; see [Compare and merge](#compare-and-merge).
- **Numbers**: hover a number (or a macro with a value) to see it in hex, decimal and binary with its set bits. `Ctrl+click` opens the **bit calculator** (also in the command palette): type a value or expression, click bits to toggle them, drag across bits to select a field and get its read expression and mask, and type a new field value.
- **Snippets**: type a prefix such as `for`, `isr`, `guard` or `reg` and press `Tab`; press `Tab` again to go to the cursor position. `Ctrl+Alt+J` searches all snippets. Settings → Code Editor → Snippets opens the JSON file to add your own.
- **TODO panel**: the checklist icon in the side bar lists every `TODO`, `FIXME`, `HACK`, `XXX` and `BUG` in the project.
- **Vim keys**: turn on in Settings → Code Editor (or *Toggle Vim Keys* in the command palette). Supports the usual motions, operators, text objects, counts, `.` repeat, visual modes, `/` search with `n` / `N`, and `:w`, `:q`, `:wq`, `:bn`, `:bp`, `:vs` and `:<line>`.

![Map viewer and bit calculator](screenshot-embedded.png)

## SSH and Telnet

Open **SSH** in the activity bar to log in to a board, gateway or server using SSH or Telnet.

- Type an address in the box at the top and click **Connect** or press Enter. Examples include `pi@192.168.1.5`, `root@10.0.0.2:2222` or `telnet://192.168.1.1`. The host is saved in the list on the left. Click a saved host to connect (or switch to it if it is already open); right-click to edit, duplicate, copy the address, open another session or delete it. Saved hosts can also be opened from the command palette.
- Several sessions can stay open. The tab strip becomes a session picker on narrow panes. Open it to switch or close the current session. Press Enter in a disconnected terminal to reconnect.
- SSH runs the system OpenSSH client (`ssh` on Linux; on Windows 10 and later, add *OpenSSH Client* under Settings → Apps → Optional features). Your keys, `ssh-agent` and `~/.ssh/config` all work. Passwords are typed in the terminal and QCCOM never stores them.
- **Edit host** sets a name, private key, upload folder, extra `ssh` arguments and commands to run after login (one per line).
- **Remote files** opens the file browser to the left of the SSH terminal. Browse, upload, and download through the host's SFTP subsystem. A password-based host may prompt again when the browser first connects. The browser reuses that connection for subsequent transfers. The **SCP** menu lets you transfer files by path on hosts that offer legacy SCP.
- Telnet negotiates the terminal type and window size, so full-screen programs fit the window. Telnet cannot transfer files.

## Circuits and wiring

The circuit assistant offers local wiring checks and can plot a simulated pin voltage over 1–250 ms.

**Use the circuit assistant**

1. Choose **Check wiring locally** for a model-free inspection. In **AI connection settings**, Chat Completions, Responses and Anthropic Messages all support circuit tool requests. The provider and model must also support tool calls. **Test connection** sends a test request to the selected provider.
2. Select components to limit the context to those parts and connected nets. With nothing selected, the current circuit is in scope. Enter a question and click **Preview request**, or choose **Analyze wiring**. Check the endpoint, model, component IDs, wiring and diagnostic details. Part names may contain customer information.
3. **Approve this analysis** allows up to five rounds of requests for limited local simulation and checks. This approval includes sending the resulting tool output back to the selected model during the analysis. Preview again if the model, endpoint, selection or circuit changes. Approve each new analysis separately. Verify simulation results with physical measurements.

The oscilloscope opens below the canvas. Drag its top edge to resize it. Power on the starter LED circuit to see live probe and series ammeter readings. Select Voltage or Current to change units. Add a voltage probe to a node or insert an ammeter in series with a branch. Press R to rotate while placing or Esc to cancel. New probes take the first free channel from CH1 to CH8.

The legend shows the current value and the range in the displayed interval. Hover over the waveform to inspect channel values at a specific time. Example C5 shows PWM input and filtered output together.

![Voltage probes, current readings and PWM waveforms](gif/demo-circuit-instruments.gif)

Toolbox → *Circuits & wiring*. The left column has the parts and the examples, the canvas is in the middle, and the right column shows properties, an explanation of the selected part and the wiring check.

- **Build**: drag parts onto the canvas (or click one, then click the canvas; `R` rotates, hold `Shift` to place several). Drag from a pin or breadboard hole to draw a wire, click to add bends, number keys change the wire color. The 5 holes in a breadboard column are connected; the long strips are power rails. *Breadboard* / *Schematic* switches the view.
- **Power on** (`F5`) runs the simulation. Click buttons and switches, scroll on pots and LDRs. Overloaded parts smoke and burn; select one and click *Replace with a new one*. The speed menu slows time down; the output panel lists events such as burned parts and MCU prints.
- **Instruments**: place a multimeter, an oscilloscope probe or a logic analyzer from *Instruments*. The current meter estimates battery life and ranks the parts by power; *Measure real current* reads an INA219 / INA226 over a serial port.
- **MCU pins**: select a board and set each pin's mode, then add rules (*If… then…*). Text can use `{count} {temp} {hum} {dist} {t} {adc:A0} {v:A0}`. *Generate code* writes Arduino, STM32 HAL, ESP-IDF or 8051 code with the same behavior.
- **Modules** (ESP-01, ESP32, HC-05, JDY, HM-10, Air780E, EC800M, ML307, GPS) answer AT commands; their network connections are real. A USB-TTL adapter or a USB-powered board appears as a serial port on the Debug page, so QCCOM can talk to the simulated circuit.
- **Examples**: 72 examples in 8 groups. Each has *How it works*, *Try it*, *What you learn* and build steps; *Reset to original example* undoes your changes.

### Wiring log

Click *Wiring log* in the circuit toolbar.

- Each row is one wire: from, to, wire color, a note and a tick when it is connected. *From circuit* lists the connections on the canvas; *Device templates* adds the usual pins of a USB-TTL, ST-Link, J-Link, ESP-Prog, CMSIS-DAP, logic analyzer or INA219.
- **Photos**: click **+** or drop a photo of the board (large photos are resized). Pick a row and click the photo to put its number there; the next unmarked row is selected automatically. Right-click a mark to remove it.
- **Hardware changes**: note bodge wires, swapped parts and cut traces with the date.
- *Export Markdown* saves a `.md` file next to the log and copies it to the clipboard.
- Logs are saved in `.qccom/wiring/` in the project folder (or in QCCOM's data folder when no project is open), several per project.

## Toolbox

![Data converter and baud calculator](gif/demo-toolbox.gif)

Click **Toolbox** on the left or press `Ctrl+Shift+B` to search the catalog and open a tool. Closing the catalog returns to your workspace. A green dot marks running or connected tools.

Type in the search box above the list to filter tools (Enter opens the first match). Right-click a tool and choose *Pin to top* to put it in a *Favorites* group. Every tool can also be opened from the command palette (`Ctrl+Shift+P`, then type its name).

The *Communication* tools (TCP, UDP, MQTT, Bluetooth LE, WebSocket, SSH / Telnet, HTTP API) are described in their own sections above. The others:

- **Modbus slave**: simulate a device for a PLC, HMI or Modbus master. Choose Modbus TCP (port: 502 on Windows, 1502 on Linux where ports below 1024 need root) or RTU on a serial port, and the slave ID. Holding registers, input registers, coils and discrete inputs are shown in an editable grid from the start address you choose (HEX toggles the display). Every request is listed with its function, address, count and result. Values written by the master update the grid.
- **MQTT broker**: an MQTT 3.1.1 broker on this computer, no Mosquitto needed. Wildcard subscriptions, retained messages, last will and keep-alive are supported; set a user name and password to require them. The page lists connected clients with their subscriptions, connection events and every message. Publish from the page, or click *Connect with the MQTT tool* to connect QCCOM's own MQTT tool to it.
- **Syslog receiver**: listens on a UDP port (514 on Windows; 5514 on Linux, where ports below 1024 need root) and parses RFC 3164 and RFC 5424 messages into time, host, program, severity and text. Filter by host, program or text, and by minimum severity. On a Linux board, `syslogd -R <pc-ip>:5514` (busybox; the page shows this command with your address) or a `*.* @<pc-ip>:5514` rsyslog rule sends logs here.
- **Ping / ports**: continuous ping with a latency chart, min / average / max and loss; a count of 0 pings until you stop. *TCP port check* tries a list of ports and ranges (`21-23, 80, 502`) and shows which are open.
- **Subnet calculator**: type `192.168.1.10/24` or an address and mask to get the network, broadcast, usable range, host count, wildcard and binary forms. Type another address under *Compare* to check whether it is in the same subnet.
- **Checksums**: type HEX bytes or text and see SUM8 / SUM16 / XOR / LRC and 14 CRC presets (CRC-8, CRC-16/MODBUS, CCITT, XMODEM, CRC-32…) at once, with the result in both byte orders. *Custom CRC* takes any width, polynomial, initial value, input / output reflection and final XOR. Drop files on the tool (or *Choose File…*) for their CRC32, MD5, SHA1 and SHA256; paste an expected value to check it.
- **Timestamps**: converts Unix seconds, milliseconds, `0x` hex and date-times into each other, with the current time ticking at the top.
- **Regex tester**: matches are highlighted in the test text and listed with their groups; the replace box previews `$1`-style replacements.
- **Font & image to C**: *Text* draws each character with any TTF / TTC font (system fonts are listed, or pick a file) into a W×H cell; adjust size, offset and stroke weight. *Image* scales a PNG, JPG, BMP or GIF to the size you want and outputs monochrome (threshold or dithering) or RGB565 / RGB565 byte stream / RGB888 / 8-bit gray. Scan modes: row by row, column by column, page by page (SSD1306 and most OLEDs) and column-page; MSB or LSB first; inverse. The preview shows exactly the bits that are output. Copy the C array or save it as a header.
- **Color converter**: HEX, `rgb()`, RGB888, RGB565 (also as bytes), RGB555, HSV and gray; the RGB565 swatch shows how the color will look on the display.
- **ASCII table**: decimal, hex, octal and control-character names; *Show 128–255* adds the upper half. Click a hex value to copy it.

- **TFTP server**: pick a folder and a port (69 needs admin rights; the default on Linux is 6969) and click *Start server*. The page shows the U-Boot command to copy. Turn on *Allow upload* to accept `tftp put`. Every transfer is listed with its progress.
- **HTTP file server**: shares a folder with a directory listing and resumable downloads, handy for OTA tests. *Allow PUT upload* lets devices push logs with `curl -T`.
- **Device discovery**: scans the local /24 network for common ports and asks mDNS for named devices. Click a port to connect: HTTP opens the HTTP API tool, MQTT connects the MQTT tool, anything else uses the TCP client.
- **Data converter**: type HEX, text, Base64 or a number and see all the other forms, including every integer and float reading in both byte orders. Text understands `\r`, `\n`, `\t`, `\0` and `\xNN`. *Put in send bar* copies the bytes to the command bar as HEX.
- **Baud calculator**: enter the peripheral clock (`72M`, `16MHz`…) and a baud rate to get the divider register for STM32, AVR, 16550 and ESP32 and the real error. Click a chip below to try another common rate.
- **CAN**: works with SLCAN adapters (CANable, USBtin and many USB-CAN modules). Choose the adapter's serial port and bitrate and click *Open*. *Listen only* sends no ACK. Send single frames or repeat them at a period. *By ID* shows the latest data, count and period per ID, with bytes that changed in the last second highlighted; *Chronological* shows every frame.
- **USB HID**: pick a device to open it; input reports appear in the log. The first byte you send is the report ID (00 if the device does not number its reports). On Linux you may need a udev rule for `/dev/hidraw*`.

![CAN in the toolbox](screenshot-toolbox.png)

## Embedded tools

Version 1.6 adds four groups to the Toolbox. Most tools take files: click *Choose…*, type a path, or drop the file on the page. Paths and options are remembered.

### Firmware

- **Firmware convert / merge**: add HEX, BIN, S-record or ELF files (ELF loads the program segments at their load address). With one file, pick the output format and save; with several, they are merged in list order and later files overwrite earlier ones. Each BIN needs a *Load at* address; other files can be shifted with an *Address offset*. The address map shows where every file lands, and overlaps are reported. Output options: *Fill gaps* with a byte (refused when the result would be over 16 MB, which usually means a BIN has no load address), *Range only*, *Pad end to* a multiple of 4…4096 bytes, and *Split at* a list of addresses to write one file per part. The CRC32 of the output is shown before you save.
- **Update package**: pick the firmware and a *Format template*. A template is a list of fields: *Constant* (magic numbers), *Version* (`1.2.3` packed into the field), *Firmware length*, *CRC32*, *CRC16*, *Sum*, *Timestamp*, *Text*, *Reserved* and *Header CRC32* (computed over the header bytes before it). Choose byte order, *Header* / *Trailer* / *At address*, the padded header size, firmware alignment and fill byte. *Save as template* keeps your own layouts; *Restore built-in templates* brings back the three examples. The result lists every field with its offset and bytes.
- **Size diff**: choose the old and new build: two `.map` files (GNU ld, Keil armlink or LLVM lld) or two `.elf` files. The cards show ROM and RAM totals with the change; the table lists every function and variable whose size changed, largest change first. With map files the *File* tab totals by object file. Symbols are matched by name and file, and a symbol whose file was renamed is still matched. *Copy as CSV* copies the table.
- **Stack usage**: build with `-fstack-usage` (and ideally `-fcallgraph-info=su`, GCC 10+), then choose the build folder; `.su` and `.ci` files are found in all subfolders. Without `.ci` files, choose the ELF and the calls are read from the Cortex-M code (`BL` / `B.W`). *Entry points* lists the functions nobody calls (main, tasks, interrupts) with their worst-case stack; click one to see the deepest chain. Recursion, calls through function pointers and dynamic stack (`alloca`, VLAs) are flagged, because the real usage can be higher. On Cortex-M an interrupt also pushes 32 bytes (104 with the FPU context).
- **Vector table**: choose an ELF. The table is found by symbol (`g_pfnVectors`, `__Vectors`…) or section (`.isr_vector`, `RESET`…). Each slot shows the exception or IRQ, the entry address and the handler; slots still pointing at `Default_Handler` are highlighted, and *Unimplemented only* hides the rest. Load the chip's SVD in *SVD registers* to see IRQ names.

### Chip & project

- **SVD registers**: choose the chip's `.svd` file (in the Keil device pack or the cmsis-svd repository). The tree lists peripherals and their registers; the search box matches peripherals, registers and fields. Selecting a register shows its address, access and reset value, a 32-bit grid (click a bit to toggle it) and the fields with their values and enumerations; type a value read from the debugger to decode it. While an SVD is loaded, hovering `USART1->CR1` or `USART1.CR1` in the code editor shows the same information.
- **Keil / IAR project**: choose a `.uvprojx` / `.uvproj` (Keil MDK) or `.ewp` (IAR EWARM). Pick the target to see its device, defines, include paths and source groups; paths that do not exist are marked (usually a moved project). *Generate compile_commands.json* writes the file next to the project so clangd and go to definition use the real defines and include paths; *Open in code page* opens the project folder.
- **CubeMX pin table**: choose an `.ioc` file to list every configured pin with its function, user label, mode, pull and speed. Search, *Copy as CSV*, *Export CSV…*, or *Copy #defines* for the user labels.

### Hardware calculators

Values accept SI suffixes: `4k7`, `4.7k`, `100n`, `72M`.

- **Resistors**: *Divider* finds R1 / R2 pairs from E12, E24 or E96 for an input and a target voltage within a resistance range, with the error and the current. *LED resistor* gives the exact and nearest standard value and the power. *Color bands* shows the 4- or 5-band code for a value.
- **ADC / NTC**: raw reading ↔ voltage for any resolution and reference, with an optional input divider. The NTC part converts raw readings and temperatures both ways from R25 and the B value (or a pasted R-T table), with the NTC to GND or to Vref, draws the curve, and generates a C lookup table for a temperature range and step.
- **Timer / PWM**: from the timer clock, frequency and duty, finds PSC / ARR / CCR with the best resolution and the exact error (16-bit counter unless *32-bit counter* is on), shows the waveform and other combinations, and prints the STM32 HAL lines.
- **I2C pull-ups**: minimum and maximum pull-up resistance from the supply voltage, bus capacitance and mode, and a suggested E24 value.

### Data & protocols

- **Struct parser**: paste a C struct (typedefs, nested structs, unions, enums, arrays, bit fields, `#pragma pack`, `__attribute__((packed))`, `#define` constants) and the received bytes in HEX. Choose the struct if there are several; every field is listed with its offset, raw bytes and value. Options: byte order, *Pack everything*, 64-bit pointers. In the code editor, select a struct (or put the cursor in it) and right-click → *Edit → Parse struct (Toolbox)*.
- **CBOR / MsgPack / Protobuf**: paste HEX or Base64 (toggle *Base64*); the format is detected automatically or chosen by hand. The tree shows keys, types, offsets and values; Protobuf fields show the field number and wire type, and length-delimited fields are tried as nested messages and strings. *Copy as JSON*.
- **VCD waveforms**: choose a `.vcd` file from PulseView / sigrok, Saleae (export as VCD) or a Verilog / VHDL simulator. Scroll to zoom, drag to pan, left-click to set cursor A and right-click for cursor B; the time between them and the matching frequency appear at the top. Select a signal and press `←` / `→` to jump to its previous / next edge. Buses are shown as hex values.
- **QR code**: *Text / URL* or *Wi-Fi* (network name, password, security, hidden). Choose the error-correction level, then *Save PNG…* or *Copy as C array* (one bit per module, row by row) for a display. The Wi-Fi password is kept only while the app is open.

## Terminal panel

Click **Import environment** next to the build, flash and clean tasks. Choose the toolchain’s **bin directory** or a UTF-8 environment file. You can also paste the path. Give it a name and choose **Save and activate**. QCCOM opens a new terminal in the project directory. Task buttons use the active terminal. Existing sessions keep their environment, and subsequent local terminals use the selected profile.

An environment file can contain the following entries.

```dotenv
BOARD=DemoBoard
PATH_PREPEND=toolchain/bin
```

Use one assignment per line. Blank lines and lines starting with `#` are skipped. `PATH_PREPEND` accepts an absolute directory or one relative to the file and preserves the inherited PATH. QCCOM stores the profile name and path and reads the file when starting a terminal. Select **System environment** to open a session with the original environment.

![Custom send buttons and a build using a named environment](gif/demo-send-environment.gif)

`` Ctrl+Shift+` `` (or `Alt+F12`, or the terminal icon in the activity bar) opens a command line at the bottom of the window, in the project folder. On Windows you can choose PowerShell, cmd, Git Bash or WSL; on Linux your login shell, bash, zsh or fish. The `+` button opens another tab (`Ctrl+Shift+5`) and the arrow next to it picks the shell. `Ctrl+click` a `file:line` in the output, such as a compiler error or grep result, to open it in the editor. When a shell exits, press Enter to start it again. The panel can be maximized and remembers its height.

- **Tasks.** The buttons in the panel header run a command in the current terminal. The defaults are build (`make -j8`), flash (`make flash`) and clean (`make clean`); right-click a button (or *+ Task*) to edit them.
- **Problems.** Errors and warnings from GCC / Clang, Keil / MSVC and IAR in the output are counted in a badge. Click it for the list, and click an entry to open the file at that line.
- **Command blocks.** Every command you type gets a mark in the left margin. Click a mark to copy that command with its output; `Ctrl+↑ / ↓` jump between commands.
- **Find** (`Ctrl+F`) searches the output and scrollback; Enter and Shift+Enter move between matches. Right-click → *Save output…* writes everything to a file. `Ctrl+wheel` changes the font size (*Reset font size* in the right-click menu).
- **Tabs.** Double-click a tab to rename it; right-click to give it a color or show it side by side with another terminal. A dot on a tab means new output.
- When a command that ran for a while finishes and QCCOM is in the background, a notification tells you.
- Drop files on the panel to insert their paths.
- The shell starts with a UTF-8 locale (and `chcp 65001` / a UTF-8 console on Windows, `core.quotepath=false` for Git), so Chinese file names and output are shown correctly.

Drag the upper edge of the bottom terminal to resize it. Double-click the grip to reset the height. In narrow windows, open **More** on the terminal header for build, flash and custom tasks.

In **Settings → Keyboard shortcuts → App-wide command shortcuts**, record a combination, enter a one-line command, and click **Apply**. The shortcut types into the focused input or terminal in QCCOM. **Append Enter** submits the command in a terminal. To paste with one click, check **Right-click paste in the terminal** in the bottom terminal's context menu. Shift+right-click opens that menu so you can uncheck the option. You can also change it under **Settings → General**.

The local terminal accepts input while MCU detection runs. If you already typed in the tab, select the new **MCU** tab to use the discovered environment.

![Split editor and terminal panel](screenshot-shell.png)

## Git viewer

Click the branch icon in the activity bar. It opens the repository that contains the code-viewer folder, or you can pick another one. It needs `git` to be installed and in your `PATH`.

Open **Git tools** in the sidebar or under **More Git actions** in narrow windows. Use the toolbox icon to return to the tool list. Press Esc to close the panel once any write has finished.

Search for `Git` in the **Feature tour** for eight guided tasks. Click **Play GIF** or select a step. **Read more** and **Watch demo** link the instructions to each clip. Demos use offline samples. Click **Open** to switch to your own project.

- **Compare branches**. Select another local or remote-tracking branch. Use **Current only** or **Selected only** to see commits reachable from one side only. Counts cover the full histories. Search filters the list below. **File diff** compares the two tips without checking out code or changing the staging area. Cherry-picked commits with different IDs can count on both sides.
- **Compare commits**. Select a commit and click **A/B**, or hover over a row and click **A**. Click another row to choose B. Cancel with **×**. Alternatively, right-click a commit and choose Select for comparison. Right-click another one and choose Compare with selected, or compare directly with HEAD. Click a file to view its diff, or swap the endpoints. The comparison excludes uncommitted changes and leaves the working tree alone.
- **Filter history** by message, `author:Alex` or `path:src/main.c`. Paths are relative to the repository root. Directories such as `path:src/` also work. Use one filter at a time.
- **Branch card**: the current branch, its upstream, ahead / behind counts and the number of uncommitted changes. The buttons fetch from all remotes, refresh, and open a different repository.
- **Working tree changes**: staged, unstaged and untracked files. Click one to see its diff.
- In **History**, use ↑ / ↓ to select a commit and scroll to load more. Hover over a row for details and the full hash. The graph and branch or tag labels adapt to narrow panes. When the checked-out commit is in the loaded results, click **HEAD** to locate it without switching branches or clearing filters.
- **Follow HEAD** is optional. When an external commit or checkout changes the current commit, click **HEAD updated** to locate the new commit or turn on **Follow HEAD** to jump automatically. Hover over the icon next to HEAD in narrow panes. Selecting another commit, the working tree or a diff stops following. Neither action checks out code or clears history filters.
- **Automatic refresh** combines bursts of local changes after shell commands, external edits and window focus changes. In Git, review the latest local branches, staged and unstaged paths and working tree diff. Fetch first to see changes made only on the remote server.
- **Switch branches.** Click a branch in the sidebar to filter history. Double-click it to switch. In a narrow pane, use **Switch branch** to find local and remote branches. Switching to a remote branch can create a local tracking branch. Checking out a tag directly gives a detached HEAD. Review any warnings about uncommitted changes before switching.
- **Check out from history.** Double-click a commit or right-click and choose **Check out this commit**. QCCOM checks which branches point to that commit. If a local branch and its upstream both point there, only the local branch is listed. Choose a branch if several remain. If none point there, confirm to enter detached HEAD. Double-click your original branch to return.
- **If switching fails**, open affected unsaved files, review working tree changes or copy the original error. Refresh and select the commit again if the branch moved. If another worktree has the branch checked out, open the directory in the message or switch to a different branch there first.
- **Commit details** show the message, author, date, parents and change totals. Click a file to inspect its diff. Outside a two-commit comparison, double-click a line with a new line number to open it in Code.
- Use the arrows in the **diff toolbar** to cycle through hunks. Old and new line numbers stay visible as you scroll sideways. Toggle **¶** for spaces and tabs. Added lines flag trailing whitespace. Short replacements highlight changed words, while large changes may use whole-line highlighting. Right-click a line for **Copy line** or **Copy hunk patch**.
- **Commit and push**: the commit box at the top of *Working tree changes*; *Generate* drafts a message from the staged files and changed functions. With nothing staged, *Commit all* commits every change. `Ctrl+Enter` commits. Stage, unstage or discard single files from their context menu, or open a file's diff and use *Stage hunk* / *Unstage hunk* on each block. Before committing, QCCOM checks for unsaved files, conflict markers, build outputs, files over 5 MB, likely secrets and changed sensitive files; you can commit anyway.
- **More (⋯)**: pull and merge, push, undo the last commit (changes stay staged), stash and restore, create a tag (the next version is suggested), record firmware size and update submodules. Submodules are listed with their state.
- **Firmware size**: every commit made in QCCOM records ROM / RAM from the newest `.map` / `.elf`; *Firmware size* in the sidebar lists them with the change per commit.
- The **status bar** shows the current branch with ahead / behind counts (`main ↑1 ↓2`); click it to open the Git page.

### Browse this revision

Right-click a commit or use the folder icon in its details. Filter by filename or path. In text mode press Enter to search, then select a match to jump to its line. The snapshot is read-only. Previews are limited to 2 MiB per file and searches to 500 matches.

1. Right-click a commit and choose Browse this revision. Check the commit ID at the top left. The snapshot leaves your branch unchanged.
2. Switch to Content, enter RX_TIMEOUT_MS and press Enter. Use Path to find serial.c by name. Content search shows up to 500 matches.
3. Select a match to see the file and line at that commit. If your working copy now says 600, the snapshot still shows 450. Copy code from previews up to 2 MiB.

### Branch fix matrix

Right-click the fix commit, filter customer branches and run the check. Show only rows needing review or copy the table. Git checks reachability for original commits and uses patch IDs for matching backports across the 32 most recently updated distinct tips in the filter, up to 128 non-merge commits each. Results cover local and fetched history. A change may have been reverted or rewritten.

1. Right-click the fix commit and choose Branch fix matrix. Only fetched remote history is available. Run git fetch first for recent changes.
2. Enter customer/ and check the filtered branches. The original commit is recognized by ID. Cherry-picked changes can also match by patch ID.
3. Show only results needing review, then copy the table. Patch checks cover up to 32 distinct tips and 128 non-merge commits per tip. A match may have been reverted.

### Track function or selection history

Right-click selected lines in the editor to see up to 40 recent revisions. With no selection, QCCOM uses the detected function or falls back to the current line. Local edits are approximately mapped to HEAD. New lines may have no recorded history.

1. Select lines in the editor or place the cursor inside a function. An explicit selection takes priority. With no selection the current line is used if no function is found.
2. Right-click, track the function or selection and pick a revision. View up to 40 related revisions. Find the edit that made serial_read exit early.
3. Switch between Diff and Code to copy the relevant lines. Local edits are approximately mapped to HEAD. For new lines without history, try nearby committed lines.

### Register bit changes

Click **BIT** on a Git diff or right-click a changed line. Simple paired assignments or defines can fill both values automatically. For expressions, enter the values manually. Changing `0x24` to `0x2C` sets bit 3. Load a device SVD and enter a name such as `GPIOA.MODER` to inspect changed fields. No hardware is accessed.

1. Click BIT in a file diff or right-click a changed line. BIT uses the first recognized pair in the hunk. Right-click to choose another pair or enter values manually.
2. Check the old and new values, for example 0x24 and 0x2C. XOR is 0x8. Only bit 3 changes from 0 to 1. Enter up to 64 bits in decimal, hex (0x) or binary (0b).
3. Click a changed bit to copy its mask or use SVD field names. Load the correct device SVD in Toolbox and enter GPIOA.MODER. The comparison never accesses hardware.

### Split changes

Use the split icon next to the commit controls. Review unstaged text hunks grouped by source, tests, configuration, documentation, debug logs and build output. Stage selected hunks and review the index, including previously staged changes, before committing. Handle binary, oversized or unsupported files separately.

1. Open Git tools → Split changes and review the groups. Only unstaged text is grouped. Handle binary, oversized and special cases in the working tree.
2. Preview hunks and select the fix and its tests. Select part of a file. Stage the timeout change with its test and leave the debug log in the working tree.
3. Stage the selection, then review the index in the commit panel. Staging keeps existing index entries. Review them all before committing. Analyze again if files change.

### Browse stashes

Select a stash and its working-tree or index snapshot. Review the diff and confirm a single-file restore. The stash and index are preserved. Check local edits, unsaved changes or a mismatched base before retrying a blocked restore. Confirming a deletion removes that file from the working tree.

1. Choose a stash under Git tools → Browse stashes. If the list is empty, use the Git menu to stash changes. Creating a stash changes the working tree.
2. Choose a snapshot and file, then review the diff. The working tree and index snapshots can differ. For the serial settings, check serial.ini first.
3. Restore the file and confirm the path and operation. The stash and index are kept. Confirming a deletion removes the working file. Resolve local edits first.

### Parallel worktrees

Choose a branch or commit and a new directory outside the current project. Confirm creation and open the result in a separate QCCOM window. Worktrees share repository history and have separate files and indexes.

1. Open Git tools → Parallel worktrees and choose a starting point. Start a hotfix from a release branch while keeping local files and staged work in the original window.
2. Choose a new directory outside the project, name the branch and preview. Choose an existing parent and a destination that does not exist yet. A blank branch name creates a detached HEAD.
3. Confirm creation, select the new worktree and open the project. The windows have separate files and indexes but share history. Check the branch before committing.

### Recover a commit

Search local reflogs by hash, branch name or message. Check the commit and confirm a new branch name. The current branch and working tree remain in place. Expired entries may be unavailable.

1. Search for a lost branch name or hash in Git tools → Recover a commit. Search covers the latest 2,000 local reflog entries. Expired or missing records may be unavailable.
2. Select the entry before switching away and check its message and ID. Checkout events may point to the destination. Look for the entry before the switch when searching the old name.
3. Name the new branch, preview recovery and confirm creation. Recovery creates a branch and preserves your current branch and local edits. Inspect the new tip in the branch list.

## Compare and merge

The compare icon in the activity bar (`Ctrl+Shift+M`) opens the **Compare** page. Its home tab takes a left and a right path (type them, use the file / folder buttons, or drop files on the page: two at once compare right away, one at a time fills left then right). *Compare* picks the mode by itself; the buttons next to it force folder, text, hex, table or three-way merge. Recent comparisons are listed below, and any comparison can be kept with **⋯ → Save as session**. Each comparison opens as its own tab; a dot on a tab means unsaved edits.

The same comparisons start from right-click menus:

- **Code page**: in the file tree, *Select as left side for compare* on one file or folder, then *Compare with "…"* on another, or *Compare with Git HEAD*. On an editor tab, *Compare with… → Saved version* (your unsaved edits against the file on disk), *Git HEAD*, another open tab, or any file.
- **Git page**: in *Working tree changes*, *Compare with HEAD*; in a commit, right-click a file → *Compare in Compare page* (the file before and after that commit). Files with merge conflicts are listed under *Merge conflicts*; a click opens the three-way merge.
- **System file manager**: see [System right-click menu](#system-right-click-menu).

### Text

Lines are paired side by side. Changed lines are tinted, the changed words inside them are highlighted, and lines that exist on one side only are hatched on the other. When a line was inserted next to a modified one, similar lines are still kept on the same row. The strip on the right shows every change in the file; click it to jump.

- `F7` / `Shift+F7` (or `Alt+↓ / Alt+↑`, or the arrows in the toolbar) go to the next / previous change.
- The chips **Whitespace**, **Case**, **Comments** and **Blank lines** ignore those differences (they are then shown in a faint violet instead). **Differences only** hides unchanged lines except three around each change.
- **Editing**: double-click a line to edit it, `Enter` to accept (`↑ / ↓` accept and move to the next line), `Esc` to cancel. Right-click a line to insert or delete lines, copy it, or open it in the Code page.
- **Copy a change across**: the arrows in the middle column replace the other side's block with this one; `Alt+→` / `Alt+←` do the same for the current change. `Ctrl+Z` undoes. `Ctrl+S` or the *Save* buttons write the file back with its original encoding (UTF-8 or GBK), BOM and line endings. Sides that come from Git or from unsaved editor content are read-only.
- **Alignment points**: if the automatic pairing is wrong, right-click a line on the left → *Set as alignment point (left)*, then a line on the right → *(right)*. The two lines are paired and everything else is aligned around them.
- The toolbar also swaps the sides, reloads both files (`F5`) and exports an **HTML report** with three lines of context around each change, which opens in any browser.

![Text compare](screenshot-compare.png)

### Folders

Both trees are listed side by side with size and modified time; the newer time is highlighted. The middle column shows `=` for identical, `≠` for different, and an arrow for items that exist on one side only. Folders show how many differences they contain, and at first only folders with differences are expanded.

- By default files are compared by size and time, and files with the same size but a different time are checked byte by byte in the background. **By content** checks every file byte by byte.
- **Filters** (funnel icon) skip files and folders: separate entries with `;` or new lines, end folder names with `/`, and use `*` and `?`. The default skips `.git/`, `.svn/`, `.vs/`, `build/`, `*.o`, `*.obj` and `*.d`.
- Double-click (or `Enter`) a file to compare it in a new tab; `←` / `→` collapse and expand folders.
- Right-click an item to copy it to the other side, delete it on either side (after a confirmation), show it in the file manager, open it in the Code page or copy its relative path.
- **Sync…** offers *Update right*, *Update left*, *Update both* (newer file wins), *Mirror to right* and *Mirror to left* (these also delete files that exist only on the target side). Every operation is listed for confirmation before anything is copied or deleted. Copies keep the modified time.
- **HTML report** lists every file with its status, size and time.

![Folder compare](screenshot-compare-folder.png)

### Hex

BIN files are compared byte by byte. With **Auto-align** on (the default, for files up to 8 MB), inserted or deleted bytes are detected and shown as `--` on the other side, so the rest of the file still lines up. Intel HEX and S-record files are compared by address: record order and line length do not matter, and gaps between segments are shown as `⋯`. The toolbar shows how many bytes differ, jumps between differing ranges, and exports or copies the list of ranges (address on each side, length, bytes).

### Three-way merge

The top shows the left, base and right versions side by side; blocks changed on one side only are merged automatically (blue for left, green when both sides made the same change), and conflicts are red. Above each conflict, choose **Take left**, **Take right**, **Left + right**, **Right + left** or **Take base**; click the selected button again to undo the choice. **Take left for all** / **Take right for all** decide every conflict at once.

The merged result at the bottom can be edited directly; unresolved conflicts are written with the usual `<<<<<<<` / `|||||||` / `=======` / `>>>>>>>` markers, shown in red. Drag the divider to resize. **Save** (`Ctrl+S`) writes the result; for a Git conflict, **Save and mark resolved** also runs `git add`. To merge any three files, fill in *Base* on the home tab and press *Three-way merge*; the result is written to the left file.

### Tables

CSV and TSV files (comma, semicolon, tab or `|` separated, detected automatically) and linker `.map` files (as a table of symbol, object, section and size) are compared row by row. Rows are matched by the **key column** (the first column by default, symbol + object for map files) or by row order. Changed cells show `old → new`; a Δ column shows how much the size column changed, and **Sort by change** puts the largest changes first. *Copy differences* puts a CSV of the changed rows on the clipboard.

### External tools

If Beyond Compare, WinMerge, Meld or KDiff3 is installed, **⋯ → Open with …** on a comparison tab opens the same two files in it.

## System right-click menu

On first launch, QCCOM offers to add Open and Compare to the file manager if the entries are missing. The option is checked by default and takes effect when confirmed. Skip dismisses the prompt for subsequent launches. The setting remains available under Settings → General.

Settings → General → **System context menu** adds QCCOM to the file manager. No administrator rights are needed, and turning the switch off removes everything again.

- **Windows**: right-click a file → **Open with QCCOM** (source files open in the editor, `.log` files in the log view, map / ELF / HEX / BIN files in their viewers), a folder or the background of a folder → **Open with QCCOM** (opens it as a project). **Compare with QCCOM** on two selected files or folders compares them; on one item it is set as the left side, and the next one you pick is compared with it. On Windows 11 these entries are under *Show more options*.
- **Linux**: adds QCCOM to *Open With* in the file manager, two Nautilus scripts (*Scripts → Open with QCCOM / Compare with QCCOM*) and a Dolphin service menu.

If QCCOM is already running, the file goes to the open window instead of starting a new one. If you move the program, turn the switch off and on again. The same works from a terminal: `qccom --file a.c`, `qccom --project ~/fw`, `qccom --compare old.bin new.bin`.

## Theme

Preview Obsidian, Aurora, White porcelain, Dark, Light, Indigo, Black Gold, Pine, Porcelain, Graphite, Dusk Rose, Glacier, Celadon, Night Flight and Wisteria or follow the system in Settings → Appearance. Editor backgrounds and syntax colors follow the theme. Your custom colors take precedence. Use the gear menu or command palette to switch. Independent tools read the selected theme at launch.

In **Settings → Appearance → Surface style**, preview seven styles for navigation, tabs and overlays. Choose Flat, Soft (default), Glass, Brushed metal, Porcelain, Aurora or Ink. In a split editor, an outline marks the pane that receives keyboard input.

On Windows 10 / 11 the window title bar follows the theme (dark or light; on Windows 11 its color, text and border match the app).

**Background image** (Settings → Appearance): show a picture behind the code editor, the terminal panel and the serial terminal, either one image for all three or one each. Set the opacity (10–25% keeps text easy to read) and the fit: fill, fit centered, tile, bottom right, or *fade from left*, which keeps the code side clean. *Hide / show background image* in the command palette toggles it.

## Language

QCCOM follows the system language on first start. To change it, open the gear menu → Language, or search *language* in the command palette. Choosing **Follow system** returns to automatic detection. The change takes effect immediately.

Supported: English, 简体中文, 繁體中文, 日本語, 한국어, Deutsch, Français, Español, Русский, Português.

## Community and feedback

Open **Community & feedback** from the activity bar or **Settings → General**. Press `/` to search titles and posts. Use `J` / `K` to move, Enter to open, `V` to vote on a request, `R` to reply and `N` to post. **Mine** lists posts you participated in. Check notifications for replies, accepted answers and changes to feature requests.

For a serial issue, select relevant log lines, right-click and choose **Ask the community**. With no selection, only the current line is included. The draft contains the excerpt, QCCOM version and operating system. Add the port settings, steps, expected result and actual result. Remove passwords, tokens and device identifiers before posting. Review screenshots before pasting or dragging them in. **Settings → About → Report an issue** opens GitHub Issues.

### Fault reports and privacy

After a crash or a prolonged UI stall, QCCOM tries to save a local report. At the next launch, review it, defer it or discard it. `possible-ui-stall` means a long UI frame was detected. It does not establish a cause. The report contains only the fault type, QCCOM version, operating system and processor architecture. It excludes serial data, logs, file paths, stack traces and secrets.

- **Automatically post diagnostic reports** is off by default. Sign in to the community to confirm public posting manually or authorize automatic posting on later launches in **Settings → General**. Consent applies to this window, account and server. Each window attempts automatic posting at most once per 24 hours.
- **Send anonymous usage stats** has its own switch in **Settings → General**. Open **What’s collected** or turn it off. The statistics cover a random device ID, version, OS, language, usage time and feature open counts.

## Updates

A few seconds after start, QCCOM checks for a newer version. If one exists, a card in the bottom-right corner shows the version, date and release notes, with **Update now**, **Later** and **Skip this version**. After the download is verified, **Restart and update** replaces the program and starts the new version. Your settings are kept.

- Gear menu → **Check for updates** checks at any time. If the check fails, the full error message is copied to the clipboard so you can paste it into a bug report.
- Settings → General, or the switch on the card, turns the automatic check off.
- On Linux, an update is downloaded automatically only if the publisher provides a Linux build. Otherwise **Open download page** takes you to the Releases page.

Publishers: see [UPDATE_SERVER.md](UPDATE_SERVER.md).

## Keyboard shortcuts

**Schemes**: Settings → Keyboard Shortcuts offers QCCOM, VS Code, Source Insight and Keil layouts (for example `F8`/`F3`/`F4` highlights and `Alt+,` back in Source Insight, `Ctrl+-` back in Keil). Bindings you changed yourself always win.

Every shortcut can be changed in Settings → Keyboard Shortcuts (`Ctrl+K Ctrl+S`): click a key to record a new one, right-click to reset or remove, and add more than one binding per command. Two combos pressed in a row make a sequence such as `Ctrl+K Ctrl+T`; the status bar shows the first half while it waits. Conflicts are flagged, and the whole set can be exported to or imported from a JSON file. The tables below list the defaults.

**Everywhere**

| Keys | Action |
|---|---|
| Ctrl+Shift+P | Command palette (also F1 outside Code) |
| Ctrl+, | Settings |
| Ctrl+K Ctrl+S | Keyboard shortcuts |
| Ctrl+K Ctrl+T | Toggle dark / light theme |
| Ctrl+Shift+D / E / G / M / B | Debug / Code / Git / Compare / Toolbox page |
| Ctrl+Shift+I | Show / hide AI chat |
| Ctrl+Shift+N | New window |

**Debug page**

| Keys | Action |
|---|---|
| F5 | Connect / disconnect |
| Ctrl+F | Search the log. In the compact layout, use Enter / Shift+Enter in the search field for the next or previous match. Esc clears the search and restores all lines. |
| Enter / Shift+Enter | Next / previous match |
| Ctrl+L | Clear |
| Ctrl+S | Save the log |
| Ctrl+P | Pause / resume |
| Ctrl+K | Focus the command bar |
| Ctrl+B | Show / hide the sidebar |
| Ctrl+J | Show / hide quick commands |
| Alt+1 … 9 | Send quick command 1–9 of the current group |
| Ctrl+A | Select the whole log |
| Ctrl+C | Copy the selection |
| Esc | Clear the selection |
| Ctrl+\` | Switch between Log and Terminal |
| Ctrl+M | Insert a marker |
| Ctrl+F2 / F2 / Shift+F2 | Bookmark the line / next / previous |
| Ctrl+Shift+W | Show / hide the plot |
| Ctrl+Shift+H | Filter & highlight rules |
| Ctrl+O | Open a log file |
| Tab | Complete an AT command |
| Ctrl+Enter | Send (multi-line input) |

**Code viewer**

| Keys | Action |
|---|---|
| F1 | Find files and text |
| Ctrl+Shift+T | Reopen closed file |
| Ctrl+P | Quick open |
| Ctrl+T | Go to a symbol in the workspace |
| Ctrl+Shift+O | Go to a symbol in the file |
| Ctrl+G | Go to a line (code) / a time (log) |
| Ctrl+O | Open a file |
| Ctrl+Shift+F | Search everywhere |
| Ctrl+Shift+E | Show the explorer |
| Ctrl+F / Ctrl+H | Find / replace in the file |
| Ctrl+\\ | Split editor |
| Ctrl+Shift+\` / Alt+F12 | Show / hide the terminal panel |
| Ctrl+Shift+5 | New terminal |
| F12 / Ctrl+click | Go to definition |
| Shift+F12 | Find references |
| Ctrl+I | Review selected code |
| Ctrl+Space / Ctrl+Shift+Space | Completion / parameter hints |
| Ctrl+Alt+M / Ctrl+. | Diagnostics / quick fixes |
| Ctrl+Alt+R | Semantic rename |
| Alt+← / Alt+→ | Back / forward (across pages too) |
| Ctrl+Tab | Recently used pages, tools and files |
| Ctrl+Alt+\\ | Open / close the side page |
| Ctrl+Alt+Enter | Swap main and side page |
| Ctrl+Alt+Shift+→ / ↓ | Side page on the right / at the bottom |
| F11 | Focus mode (no automatic side pages) |
| Ctrl+PgDn / Ctrl+W | Next tab / close tab |
| Ctrl+S | Save |
| Ctrl+= / Ctrl+- | Font size |
| Ctrl+Shift+Y | Context window |
| Ctrl+Shift+R | Call hierarchy |
| Ctrl+F2 / F2 / Shift+F2 | Toggle bookmark / next / previous |

**Editor**

| Keys | Action |
|---|---|
| Ctrl+Z / Ctrl+Y | Undo / redo |
| Ctrl+/ | Toggle line comment |
| Alt+↑ / Alt+↓ | Move line |
| Shift+Alt+↑ / ↓ | Copy line |
| Ctrl+Shift+K | Delete line |
| Ctrl+L | Select line |
| Ctrl+Enter / Ctrl+Shift+Enter | Insert line below / above |
| Ctrl+D / Ctrl+Shift+L | Add next occurrence / select all occurrences |
| Ctrl+Alt+↑ / ↓ | Add cursor above / below |
| Alt+click / Alt+Shift+drag | Add cursor / column select |
| Ctrl+Shift+\ | Go to matching bracket |
| Ctrl+Shift+[ / ] | Fold / unfold |
| Ctrl+K Ctrl+0 / Ctrl+K Ctrl+J | Fold all / unfold all |

On macOS-style keyboards, Ctrl may be shown as ⌘. QCCOM uses the platform's command key.

## Troubleshooting

**Portable mode.** If a folder named `qccom-data` exists next to the program, settings and recovery data are stored there instead of the user profile, so QCCOM can live on a USB stick. Settings → General → Portable mode creates it for you.

**No ports on Linux, or "Permission denied".** Add yourself to the `dialout` group (`uucp` on Arch): `sudo usermod -aG dialout $USER`, then log out and back in. Some distributions also need `brltty` removed for CH340 adapters.

**No ports on Windows.** Install the driver for your USB-serial chip (CH340, CP210x, FTDI or PL2303) and check Device Manager.

**Garbled text.** Try **⚡ Auto** for the baud rate, or switch the encoding (GBK for many Chinese-language firmwares).

**Windows SmartScreen warning.** The executable is not code-signed yet. Click **More info → Run anyway**, or unblock the file in its Properties.

**The Git page says Git was not found.** Install Git from https://git-scm.com and restart QCCOM.

**Update failed: no permission to replace the program.** The executable is in a protected folder such as `Program Files`. Move it to a folder you own, or run the new version manually.

**Where are my settings?** On Windows they are in `%APPDATA%\qccom\data\app.ron`, and on Linux in `~/.local/share/qccom/app.ron`. Delete the file to reset everything.

Found a bug? Please open an issue at https://github.com/zenghi/QCCOM/issues.
