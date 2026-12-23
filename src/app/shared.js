// What more than one of the app's parts needs. Its methods are in the files beside this one, one
// class to a file, installed on `OverseerApp.prototype` by `main.js`.

// Nothing is silenced here any more.
//
// This used to replace console.log and console.debug with no-ops outside debug mode, to keep
// the console quiet. It silenced nothing of ours - every one of the frontend's ~113 log calls
// already sits inside `if (DEBUG_MODE)` - and what it did silence was whoever had the page
// open. Anything typed into the console printed nothing, on this page and no other, which is
// a confusing thing to meet and cost a debugging session to work out.
//
// Quiet belongs at the call site, where you can see it. Replacing a global takes the console
// away from someone who has not agreed to give it up.

// Debug is opt-in only via ?debug=1; localStorage flag is ignored to avoid accidental noise
export const DEBUG_MODE = (() => {
    try {
        const qs = typeof window !== 'undefined' && window.location && typeof window.location.search === 'string' ? window.location.search : ''
        return !!(qs && qs.includes('debug=1'))
    } catch { return false }
})();
