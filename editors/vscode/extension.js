// Starts `nozomi lsp` and connects the editor to it.
//
// The server can run code of the opened folder: for a project with Rust crates
// it calls `cargo`, which runs their build scripts. So it only starts in a folder
// that is trusted, and a folder has no say in which program is started.

const fs = require('fs');
const os = require('os');
const path = require('path');
const { commands, env, Uri, window, workspace } = require('vscode');
const { LanguageClient } = require('vscode-languageclient/node');

const INSTALL = 'https://github.com/nozomi-lang/nozomi#install';

// Two, because an icon in VS Code belongs to a language and not to a file name.
const LANGUAGES = ['nozomi', 'nozomi-interface'];

let client;
let output;
// Each start and stop waits for the one before.
let last = Promise.resolve();

function isProgram(file) {
  try {
    fs.accessSync(file, fs.constants.X_OK);
    return fs.statSync(file).isFile();
  } catch {
    return false;
  }
}

// The full path, so that a `nozomi` in the opened folder is never taken. `cargo install` puts it in
// a folder that an editor which wasn't started from a terminal may not know.
function findInstalled() {
  const name = process.platform === 'win32' ? 'nozomi.exe' : 'nozomi';
  const cargo = process.env.CARGO_HOME ?? path.join(os.homedir(), '.cargo');
  return [...(process.env.PATH ?? '').split(path.delimiter), path.join(cargo, 'bin')]
    .filter((folder) => path.isAbsolute(folder))
    .map((folder) => path.join(folder, name))
    .find(isProgram);
}

async function sayNotFound(message) {
  const setPath = 'Set the Path';
  const install = 'How to Install';
  const choice = await window.showErrorMessage(message, setPath, install);
  if (choice === setPath) commands.executeCommand('workbench.action.openSettings', 'nozomi.path');
  if (choice === install) env.openExternal(Uri.parse(INSTALL));
}

function findProgram() {
  const setting = workspace.getConfiguration('nozomi').get('path').trim();
  if (setting === '') {
    const found = findInstalled();
    if (!found) sayNotFound('`nozomi` is neither on the PATH nor in `~/.cargo/bin`, so Nozomi files only have colours.');
    return found;
  }
  const file = setting.replace(/^~(?=[/\\])/, os.homedir());
  if (path.isAbsolute(file) && isProgram(file)) return file;
  sayNotFound(`The setting \`nozomi.path\` must be the full path of a program, and \`${setting}\` isn't.`);
  return undefined;
}

async function stop() {
  const running = client;
  client = undefined;
  // It throws when the server isn't running, for example after a failed start.
  await running?.dispose().catch(() => {});
}

async function start() {
  await stop();
  if (!workspace.isTrusted) return;
  const command = findProgram();
  if (!command) return;
  client = new LanguageClient(
    'nozomi',
    'Nozomi',
    { command, args: ['lsp'], options: { shell: false } },
    {
      documentSelector: LANGUAGES.map((language) => ({ scheme: 'file', language })),
      outputChannel: output,
    },
  );
  await client.start();
}

function restart() {
  last = last.then(start).catch((error) => {
    window.showErrorMessage(`\`nozomi lsp\` didn't start: ${error.message}`);
  });
  return last;
}

function activate(context) {
  output = window.createOutputChannel('Nozomi', { log: true });
  context.subscriptions.push(
    output,
    commands.registerCommand('nozomi.restartServer', restart),
    workspace.onDidGrantWorkspaceTrust(restart),
    workspace.onDidChangeConfiguration((change) => {
      if (change.affectsConfiguration('nozomi.path')) restart();
    }),
  );
  return restart();
}

function deactivate() {
  last = last.then(stop, stop);
  return last;
}

module.exports = { activate, deactivate };
