// Loaded before each script by run.sh when VERIFY_BROWSER names a browser of this machine: every page opens in that one.
'use strict';
const { chromium } = require('playwright');
const executablePath = process.env.VERIFY_BROWSER;
// The browser of Playwright keeps a sandboxed frame in the process of its page, and a full Chrome gives it one of its own.
// Playwright then tells no address of such a frame and can lose a press on it, so Chrome runs here as that browser does.
const args = ['--disable-features=IsolateSandboxedIframes'];
// A script that asks for such processes itself (example.js, for faults of the focus that show only there) keeps them.
const asks = (given) => given.some((a) => /^--enable-features=.*IsolateSandboxedIframes/.test(a));
const inThat = (options = {}) => { const given = options.args || []; return { ...options, executablePath, args: asks(given) ? given : [...given, ...args] }; };
const launch = chromium.launch.bind(chromium);
const launchIn = chromium.launchPersistentContext.bind(chromium);
chromium.launch = (options) => launch(inThat(options));
chromium.launchPersistentContext = (folder, options) => launchIn(folder, inThat(options));
