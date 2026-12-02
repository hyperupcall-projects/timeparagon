(() => {
    const holdDelay = 450;
    const movementLimit = 10;
    let press = null;
    let blockedClick = null;
    let visible = null;

    const holidayCell = event => event.target.closest?.('.month-holiday');

    function hideTip() {
        if (!visible) return;
        visible.tip.hidden = true;
        visible = null;
    }

    function showTip(cell) {
        hideTip();
        const tip = cell.querySelector('.month-holiday-tooltip');
        tip.hidden = false;
        const bounds = cell.getBoundingClientRect();
        const left = bounds.left + (bounds.width - tip.offsetWidth) / 2;
        tip.style.left = Math.max(8, Math.min(left, window.innerWidth - tip.offsetWidth - 8)) + 'px';
        const top = bounds.top - tip.offsetHeight - 6;
        tip.style.top = (top >= 8 ? top : bounds.bottom + 6) + 'px';
        visible = { cell, tip };
    }

    function endPress(blockClick = false) {
        if (!press) return;
        clearTimeout(press.timer);
        if (blockClick) blockedClick = press.cell;
        if (visible?.cell === press.cell) hideTip();
        press = null;
    }

    document.addEventListener('pointerdown', event => {
        if (press) endPress(true);
        if (!event.isPrimary) return;
        blockedClick = null;
        if (event.pointerType === 'mouse' || event.button !== 0) return;
        const cell = holidayCell(event);
        if (!cell) return;
        hideTip();
        const timer = setTimeout(() => {
            if (!cell.isConnected) return;
            blockedClick = cell;
            showTip(cell);
        }, holdDelay);
        press = { cell, timer, id: event.pointerId, x: event.clientX, y: event.clientY };
    }, true);

    document.addEventListener('pointermove', event => {
        if (press?.id !== event.pointerId) return;
        if (Math.hypot(event.clientX - press.x, event.clientY - press.y) > movementLimit) {
            endPress(true);
        }
    }, true);

    function release(event) {
        if (press?.id === event.pointerId) endPress();
    }
    document.addEventListener('pointerup', release, true);
    document.addEventListener('pointercancel', release, true);

    document.addEventListener('click', event => {
        if (!blockedClick || holidayCell(event) !== blockedClick || event.detail === 0) return;
        blockedClick = null;
        // A completed hold may still generate a click on release in the WebView.
        event.preventDefault();
        event.stopImmediatePropagation();
    }, true);

    document.addEventListener('contextmenu', event => {
        const cell = holidayCell(event);
        if (cell && (press?.cell === cell || blockedClick === cell)) event.preventDefault();
    }, true);

    document.addEventListener('pointerover', event => {
        const cell = holidayCell(event);
        if (event.pointerType === 'mouse' && cell && !cell.contains(event.relatedTarget)) showTip(cell);
    });
    document.addEventListener('pointerout', event => {
        const cell = holidayCell(event);
        if (event.pointerType === 'mouse' && cell && visible?.cell === cell
            && !cell.contains(event.relatedTarget) && !cell.matches(':focus-visible')) hideTip();
    });
    document.addEventListener('focusin', event => {
        const cell = holidayCell(event);
        if (cell?.matches(':focus-visible') && !press) showTip(cell);
    });
    document.addEventListener('focusout', event => {
        if (visible?.cell === holidayCell(event)) hideTip();
    });

    function dismissTip() {
        endPress(true);
        hideTip();
    }
    document.addEventListener('keydown', event => {
        if (event.key === 'Escape') dismissTip();
    });
    window.addEventListener('blur', dismissTip);
    window.addEventListener('resize', dismissTip);
    window.addEventListener('scroll', dismissTip, true);
})();
