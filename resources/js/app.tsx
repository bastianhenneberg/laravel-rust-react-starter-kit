import '../css/app.css';
import { layoutsOf } from '@/layouts/frame';
import { syncDocumentWithPage } from '@/lib/page';
import { pageModules } from '@/wayfinder/page-modules';
import { createInertiaApp, router } from '@inertiajs/react';
import { type ComponentType } from 'react';
import { setNonce } from 'get-nonce';

// The Content Security Policy allows only styles with this request's nonce, so the libraries that add a <style> at
// run time get it: Radix (through get-nonce) and Inertia (progress bar, dialogs). Read as the element's property,
// since browsers hide the attribute once the page has loaded.
const nonce =
    typeof document === 'undefined'
        ? undefined
        : document.querySelector<HTMLMetaElement>('meta[property="csp-nonce"]')?.nonce;
setNonce(nonce ?? '');

// Every page comes from what this build renders, so a page a Cargo feature leaves out isn't bundled.
const pages: Partial<Record<string, () => Promise<unknown>>> = pageModules;
// The layouts of each page, loaded together with the page, since Inertia asks for them while it renders.
const layouts = new Map<string, Awaited<ReturnType<typeof layoutsOf>>>();

void createInertiaApp({
    resolve: async (name) => {
        const load = pages[name];
        if (!load) {
            throw new Error(`This build renders no page ${name}`);
        }
        const [module, frame] = await Promise.all([load() as Promise<{ default: ComponentType }>, layoutsOf(name)]);
        layouts.set(name, frame);

        return module.default;
    },
    serverHead: true,
    nonce,
    title: (title, page) => [title, String(page.props.name)].filter(Boolean).join(' · '),
    layout: (name) => layouts.get(name),
    progress: {
        color: 'var(--primary)',
    },
});

if (typeof document !== 'undefined') {
    syncDocumentWithPage();
}

if (import.meta.env.DEV && typeof document !== 'undefined') {
    document.addEventListener('laravel:restarted', (event) => {
        event.preventDefault();
        router.reload();
    });
}
