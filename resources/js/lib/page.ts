import { type SharedData } from '@/types';
import { router } from '@inertiajs/react';

// The root view sets these before the first paint; this keeps them right after saving, on every page after it and
// while the operating system switches between light and dark.
export function syncDocumentWithPage() {
    const systemIsDark = matchMedia('(prefers-color-scheme: dark)');
    // The page on screen, whose text is in its language, and the server's newest answer, with the user's settings.
    let shown: { component: string; props: SharedData } | undefined;
    let newest: SharedData | undefined;

    const apply = () => {
        if (!shown || !newest) return;

        const appearance = newest.auth.user?.appearance ?? 'system';
        const root = document.documentElement;

        root.lang = shown.props.locale;
        root.dir = shown.props.dir;
        root.dataset.theme = newest.theme;
        root.classList.toggle('dark', appearance === 'dark' || (appearance === 'system' && systemIsDark.matches));
    };

    const show = (page: { component: string; props: SharedData }) => {
        shown = page;
        newest ??= page.props;
        apply();
    };

    // Back and forward bring a page back with the props it had then, an appearance changed since among them, and a
    // change of the address alone carries on what is on screen. Only an answer says something new, and `success` has
    // it.
    router.on('navigate', ({ detail }) => show(detail.page));
    // A partial reload brings only what it asked for, and Inertia fills in the rest from the page on screen. Answered
    // with another page, such as the sign-in page once the session has ended, it brings all of that one.
    const partialVisits = new Map<string | undefined, string | undefined>();
    router.on('start', ({ detail: { visit } }) => {
        if ([visit.only, visit.except, visit.reset].some((props) => props.length > 0)) {
            partialVisits.set(visit.id, shown?.component);
        }
    });
    router.on('success', ({ detail: { page, visitId } }) => {
        if (partialVisits.get(visitId) !== page.component) newest = page.props;
        show(page);
    });
    // Every prefetched page carries the shared props of before the change, such as the appearance just saved. The
    // server may have made a change whose visit was interrupted, too.
    router.on('finish', (event) => {
        const { id, method } = event.detail.visit;
        partialVisits.delete(id);
        if (method !== 'get') router.flushAll();
    });
    systemIsDark.addEventListener('change', apply);
}
