import '../css/app.css';
import AppLayout from '@/layouts/app-layout';
import FeedbackLayout from '@/layouts/feedback-layout';
import PackageLayout from '@/layouts/package-layout';
import { frameOf } from '@/layouts/frame';
import { syncDocumentWithPage } from '@/lib/page';
import { createInertiaApp, router } from '@inertiajs/react';
import { setNonce } from 'get-nonce';

// The Content Security Policy allows only styles with this request's nonce, so the libraries that add a <style> at
// run time get it: Radix (through get-nonce) and Inertia (progress bar, dialogs). Read as the element's property,
// since browsers hide the attribute once the page has loaded.
const nonce =
    typeof document === 'undefined'
        ? undefined
        : document.querySelector<HTMLMetaElement>('meta[property="csp-nonce"]')?.nonce;
setNonce(nonce ?? '');

void createInertiaApp({
    serverHead: true,
    nonce,
    title: (title, page) => [title, String(page.props.name)].filter(Boolean).join(' · '),
    layout: (name) => {
        switch (frameOf(name)) {
            case 'bare':
                return FeedbackLayout;
            case 'guest':
                return [FeedbackLayout, PackageLayout];
            case 'package':
                return [FeedbackLayout, AppLayout, PackageLayout];
            case 'app':
                return [FeedbackLayout, AppLayout];
        }
    },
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
