import { type SharedData } from '@/types';
import { router } from '@inertiajs/react';

// The root view sets these before the first paint; this keeps them right after saving, on every page after it and
// while the operating system switches between light and dark.
export function syncDocumentWithPage() {
    const systemIsDark = matchMedia('(prefers-color-scheme: dark)');
    // The page on screen, whose text is in its language, and the server's newest answer, with the user's settings.
    let shown: SharedData | undefined;
    let newest: SharedData | undefined;

    const apply = () => {
        if (!shown || !newest) return;

        const appearance = newest.auth.user?.appearance ?? 'system';
        const root = document.documentElement;

        root.lang = shown.locale;
        root.dir = shown.dir;
        root.dataset.theme = newest.theme;
        root.classList.toggle('dark', appearance === 'dark' || (appearance === 'system' && systemIsDark.matches));
    };

    const show = (props: SharedData) => {
        shown = props;
        newest ??= props;
        apply();
    };

    // Back and forward bring a page back with the props it had then, an appearance changed since among them, and a
    // change of the address alone carries on what is on screen. Only an answer says something new, and `success` has it.
    router.on('navigate', ({ detail }) => show(detail.page.props));
    // A partial reload brings only what it asked for; Inertia fills in the rest from the page on screen.
    const partialVisits = new Set<string | undefined>();
    router.on('start', ({ detail: { visit } }) => {
        if ([visit.only, visit.except, visit.reset].some((props) => props.length > 0)) partialVisits.add(visit.id);
    });
    router.on('success', ({ detail: { page, visitId } }) => {
        if (!partialVisits.has(visitId)) newest = page.props;
        show(page.props);
    });
    // Every prefetched page carries the shared props of before the change, such as the appearance just saved.
    router.on('finish', (event) => {
        const { id, method, completed } = event.detail.visit;
        partialVisits.delete(id);
        if (method !== 'get' && completed) router.flushAll();
    });
    systemIsDark.addEventListener('change', apply);
}
