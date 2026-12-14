'use strict';

// The replay viewer draws the newest pose received from the live Rust process.
playing = false;
const held = new Set();
const motionKeys = new Set(['w', 'a', 's', 'd', 'arrowup', 'arrowleft',
    'arrowdown', 'arrowright', 'q', 'e']);
let automatic = false;
let restart = true;
let pending = false;
let failed = false;
let lastClock = null;
let tickBudget = 0;

function setAutomatic(value) {
    automatic = value;
    $('demo-motion').setAttribute('aria-pressed', String(value));
}

function stopMotion() {
    held.clear();
    setAutomatic(false);
}

function resetMotion(runDemo = false) {
    stopMotion();
    setAutomatic(runDemo);
    restart = true;
    failed = false;
    $('error').textContent = '';
}

function axis(positive, negative) {
    return Number(positive.some(key => held.has(key))) - Number(negative.some(key => held.has(key)));
}

$('species').addEventListener('change', () => {
    resetMotion();
    canvas.focus();
});
$('throttle').addEventListener('input', () => {
    $('percent').value = `${$('throttle').value}%`;
});
$('stop-motion').addEventListener('click', () => {
    stopMotion();
    canvas.focus();
});
$('restart-motion').addEventListener('click', () => {
    resetMotion();
    canvas.focus();
});
$('demo-motion').addEventListener('click', () => {
    if (automatic) stopMotion();
    else resetMotion(true);
    canvas.focus();
});

window.addEventListener('keydown', event => {
    if (event.target.closest?.('input,select,button,textarea,[contenteditable]') || event.altKey
            || event.ctrlKey || event.metaKey) return;
    const key = event.key.toLowerCase();
    if (key === ' ') {
        event.preventDefault();
        stopMotion();
    } else if (motionKeys.has(key)) {
        event.preventDefault();
        setAutomatic(false);
        held.add(key);
    }
});
window.addEventListener('keyup', event => held.delete(event.key.toLowerCase()));
window.addEventListener('blur', stopMotion);
document.addEventListener('visibilitychange', () => {
    if (document.hidden) stopMotion();
});

async function requestPose() {
    pending = true;
    const resetting = restart;
    restart = false;
    const ticks = Math.min(32, Math.floor(tickBudget));
    tickBudget = resetting ? 0 : tickBudget - ticks;
    const throttle = Number($('throttle').value) / 100;
    let body;
    if (resetting) {
        body = `reset ${$('species').value}`;
    } else if (automatic) {
        body = `demo ${ticks} ${throttle}`;
    } else {
        const x = axis(['d', 'arrowright'], ['a', 'arrowleft']);
        const y = axis(['s', 'arrowdown'], ['w', 'arrowup']);
        const yaw = axis(['e'], ['q']);
        body = `step ${ticks} ${x} ${y} ${yaw} ${throttle}`;
    }
    try {
        const response = await fetch('/pose', {method: 'POST', body});
        if (!response.ok) throw Error(await response.text());
        const next = await response.json();
        if (!restart) {
            frames[0] = next;
            if (resetting) fixedCenter = next.body.slice(0, 2);
            dirty = true;
        }
    } catch (error) {
        if (!restart) {
            failed = true;
            stopMotion();
            $('error').textContent = `Simulação interrompida. Use Reiniciar. ${error.message}`;
        }
    } finally {
        pending = false;
    }
}

function liveLoop(now) {
    if (lastClock !== null) tickBudget = Math.min(64, tickBudget + Math.max(0, now - lastClock) * (frames[0].tickRate ?? 60) / 1000);
    lastClock = now;
    if (!pending && !failed && (restart || tickBudget >= 1)) {
        requestPose();
    }
    requestAnimationFrame(liveLoop);
}
requestAnimationFrame(liveLoop);
