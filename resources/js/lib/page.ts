import { type SharedData } from '@/types';
import { router } from '@inertiajs/react';

// The root view sets these before the first paint; this keeps them right after saving and while
// the operating system switches between light and dark.
export function syncDocumentWithPage() {
    const systemIsDark = matchMedia('(prefers-color-scheme: dark)');
    let props: SharedData | undefined;

    const apply = () => {
        if (!props) return;

        const appearance = props.auth.user?.appearance ?? 'system';
        const root = document.documentElement;

        root.lang = props.locale;
        root.dir = props.dir;
        root.dataset.theme = props.theme;
        root.classList.toggle('dark', appearance === 'dark' || (appearance === 'system' && systemIsDark.matches));
    };

    // `navigate` covers the first page and the history, `success` the answer to a saved form; both bring new props.
    const follow = (event: { detail: { page: { props: SharedData } } }) => {
        props = event.detail.page.props;
        apply();
    };
    router.on('navigate', follow);
    router.on('success', follow);
    systemIsDark.addEventListener('change', apply);
}
