// Small progressive enhancements on top of HTMX. No frameworks.
(() => {
    "use strict";

    // ---- Toasts ---------------------------------------------------------
    const toasts = () => document.getElementById("toasts");

    function toast(message, kind = "ok") {
        const box = toasts();
        if (!box) return;
        const el = document.createElement("div");
        el.className = "toast" + (kind === "error" ? " error" : "");
        el.setAttribute("role", "status");
        const icon = document.createElement("i");
        icon.className = "fa-solid " + (kind === "error" ? "fa-circle-exclamation" : "fa-check");
        const text = document.createElement("span");
        text.textContent = message;
        el.append(icon, text);
        box.append(el);
        while (box.children.length > 3) box.firstElementChild.remove();
        setTimeout(() => {
            el.classList.add("leaving");
            el.addEventListener("transitionend", () => el.remove(), { once: true });
        }, 2200);
    }
    window.rumpToast = toast;

    document.addEventListener("htmx:afterRequest", (e) => {
        const elt = e.detail.elt;
        if (e.detail.successful) {
            if (elt?.dataset?.toast) toast(elt.dataset.toast);
        } else if (e.detail.failed || e.detail.xhr?.status >= 400) {
            toast("Something went wrong", "error");
        }
    });
    document.addEventListener("htmx:sendError", () => toast("Can't reach the server", "error"));

    // ---- Page navigation: loading bar, scroll reset, enter animation ----
    let pending = 0;
    const isPageNav = (e) => e.detail.target?.id === "content";

    document.addEventListener("htmx:beforeRequest", (e) => {
        if (!isPageNav(e)) return;
        pending++;
        document.body.classList.add("is-loading");
    });
    document.addEventListener("htmx:afterRequest", (e) => {
        if (!isPageNav(e)) return;
        pending = Math.max(0, pending - 1);
        if (!pending) document.body.classList.remove("is-loading");
    });
    document.addEventListener("htmx:afterSwap", (e) => {
        if (e.detail.target?.id !== "content") return;
        const main = document.getElementById("main");
        if (main) {
            main.style.scrollBehavior = "auto";
            main.scrollTop = 0;
            main.style.scrollBehavior = "";
        }
        const content = e.detail.target;
        content.classList.remove("enter");
        void content.offsetWidth; // restart the animation
        content.classList.add("enter");
    });

    // Letter index: scroll inside #main without polluting history.
    document.addEventListener("click", (e) => {
        const a = e.target.closest("a[data-jump]");
        if (!a) return;
        const target = document.getElementById(decodeURIComponent(a.hash.slice(1)));
        if (target) {
            e.preventDefault();
            target.scrollIntoView({ block: "start" });
        }
    });

    // ---- Progress: interpolate between server updates -------------------
    // The server only pushes status on MPD events (play, pause, seek, song change...).
    // Any element with [data-progress] carries the elapsed time at the moment it was
    // rendered; we advance it locally while playing. A fresh render (or a morph, which
    // drops the unknown data-t0 attribute) restarts the clock from the server's value.
    const fmt = (secs) => {
        const s = Math.max(0, Math.floor(secs));
        return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0");
    };

    function tick() {
        const statusbar = document.getElementById("statusbar");
        document.body.classList.toggle("is-playing", statusbar?.dataset.playing === "true");

        const now = performance.now();
        for (const el of document.querySelectorAll("[data-progress]")) {
            if (!el.dataset.t0) el.dataset.t0 = String(now);
            const duration = parseFloat(el.dataset.duration) || 0;
            let elapsed = parseFloat(el.dataset.elapsed) || 0;
            if (el.dataset.playing === "true") elapsed += (now - parseFloat(el.dataset.t0)) / 1000;
            if (duration > 0) elapsed = Math.min(elapsed, duration);
            const pct = (duration > 0 ? (elapsed / duration) * 100 : 0) + "%";

            const fill = el.querySelector("[data-progress-fill]");
            const thumb = el.querySelector("[data-progress-thumb]");
            const text = el.querySelector("[data-progress-elapsed]");
            if (fill) fill.style.width = pct;
            if (thumb) thumb.style.left = pct;
            if (text) {
                const t = fmt(elapsed);
                if (text.textContent !== t) text.textContent = t;
            }
        }
    }
    setInterval(tick, 250);

    // ---- Keyboard shortcuts ---------------------------------------------
    document.addEventListener("keydown", (e) => {
        if (e.ctrlKey || e.metaKey || e.altKey) return;
        const tag = document.activeElement?.tagName;
        const typing = tag === "INPUT" || tag === "TEXTAREA" || document.activeElement?.isContentEditable;

        if (e.key === "Escape" && typing) {
            document.activeElement.blur();
            return;
        }
        if (typing) return;

        if (e.key === "/") {
            const search = document.querySelector(".search input");
            if (search) {
                e.preventDefault();
                search.focus();
                search.select();
            }
        } else if (e.key === " " && !(tag === "BUTTON" || tag === "A")) {
            const play = document.querySelector("#statusbar .play:not(:disabled)");
            if (play) {
                e.preventDefault();
                play.click();
            }
        }
    });
})();
