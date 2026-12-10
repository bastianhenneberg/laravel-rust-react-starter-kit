import { useRef } from 'react';

/**
 * Gives the focus back to whatever had it before a dialog opened. Radix returns it only to the dialog's own trigger,
 * and ours mostly open from a button of the page, so without this the focus ends on the page itself. A caller's own
 * handlers run first and can take over by preventing the default.
 */
export function useReturnFocus(onOpenAutoFocus?: (event: Event) => void, onCloseAutoFocus?: (event: Event) => void) {
    const opener = useRef<HTMLElement | null>(null);

    return {
        onOpenAutoFocus: (event: Event) => {
            opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
            onOpenAutoFocus?.(event);
        },
        onCloseAutoFocus: (event: Event) => {
            onCloseAutoFocus?.(event);
            if (!event.defaultPrevented && opener.current?.isConnected) {
                event.preventDefault();
                opener.current.focus();
            }
            opener.current = null;
        },
    };
}
