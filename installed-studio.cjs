const { app, dialog } = require('electron');
const { spawn } = require('node:child_process');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');
const { setupUpdates } = require('./updater.cjs');

async function start(root) {
    const directory = path.join(process.resourcesPath, 'native-editor');
    const executable = path.join(directory, process.platform === 'win32' ? 'lith-native.exe' : 'lith-native');
    await fs.access(executable);
    const session = await fs.mkdtemp(path.join(os.tmpdir(), 'lith-install-'));
    const child = spawn(executable, [], {
        cwd: directory,
        env: { ...process.env, LUMA_DATA_DIR: root, LITH_RAW_NODE: process.execPath, LITH_INSTALL_SESSION: session },
        stdio: 'ignore',
        windowsHide: true,
    });
    let exited = false;
    let switching = false;
    let checkingManually = false;
    let dialogOpen = false;
    let checkTimer;
    let ready = false;
    let starting = true;
    const prompted = new Set();
    const finished = new Promise(resolve => {
        const finish = code => {
            exited = true;
            clearInterval(checkTimer);
            void fs.rm(session, { recursive: true, force: true }).catch(() => {});
            resolve(code);
            if (!starting && !switching) app.quit();
        };
        child.once('error', () => finish(null));
        child.once('exit', finish);
    });

    const request = async name => {
        try {
            await fs.unlink(path.join(session, name));
            return true;
        } catch (error) {
            if (error.code !== 'ENOENT') throw error;
            return false;
        }
    };
    const closeEditor = async () => {
        switching = true;
        try {
            await fs.writeFile(path.join(session, 'close'), '');
            for (let i = 0; i < 120; i++) {
                if (exited) {
                    if (await finished !== 0) throw new Error('The editor closed unexpectedly.');
                    return;
                }
                if (await request('save-failed')) throw new Error('Lith could not save the current edits.');
                await new Promise(resolve => setTimeout(resolve, 250));
            }
            await request('close');
            throw new Error('The editor took too long to finish saving.');
        } catch (error) {
            switching = false;
            if (exited) app.quit();
            throw error;
        }
    };

    async function showUpdate(state, manually = false) {
        if (exited || switching || dialogOpen) return;
        const available = state.status === 'ready' || state.status === 'available';
        if (!available && !manually) return;
        if (available && !manually && prompted.has(state.nextVersion)) return;
        if (available) prompted.add(state.nextVersion);
        dialogOpen = true;
        try {
            const action = state.status === 'ready' ? 'Save & restart' : 'Open downloads';
            const { response } = await dialog.showMessageBox({
                title: 'Lith updates',
                message: available ? `Lith ${state.nextVersion} is available` : 'Lith updates',
                detail: state.message,
                type: 'info',
                buttons: available ? [action, 'Later'] : ['OK'],
                defaultId: 0,
                cancelId: available ? 1 : 0,
            });
            if (available && response === 0 && !exited) {
                if (state.status === 'ready') await updates.install();
                else await updates.openDownloads();
            }
        } catch (error) {
            if (!exited) dialog.showErrorBox('Lith update', error.message);
        } finally {
            dialogOpen = false;
        }
    }

    for (let attempt = 0; attempt < 80 && !exited && !ready; attempt++) {
        await new Promise(resolve => setTimeout(resolve, 125));
        ready = await request('ready');
    }
    if (!ready || exited) {
        if (!exited) {
            child.kill();
            await finished;
        }
        return false;
    }
    starting = false;
    const updates = setupUpdates(null, closeEditor, state => {
        if (!checkingManually) void showUpdate(state);
    });
    checkTimer = setInterval(async () => {
        if (switching || checkingManually || dialogOpen) return;
        try {
            if (await request('classic')) {
                await closeEditor();
                app.relaunch({ args: [...process.argv.slice(1), '--classic'] });
                app.quit();
            } else if (await request('check')) {
                checkingManually = true;
                await showUpdate(await updates.check(), true);
            }
        } catch (error) {
            if (!exited) dialog.showErrorBox('Lith', error.message);
        } finally {
            checkingManually = false;
        }
    }, 350);
    return true;
}

module.exports = { start };
