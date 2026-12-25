import { syncDocumentWithPage } from '@/lib/page';
import { type SharedData } from '@/types';
import { type Appearance } from '@/wayfinder/pages';
import { router } from '@inertiajs/react';
import { beforeAll, expect, it, vi } from 'vite-plus/test';

function propsWith(appearance: Appearance, locale = 'de') {
    return { locale, dir: 'ltr', theme: 'default', auth: { user: { appearance } } } as unknown as SharedData;
}

function fire(name: string, detail: object) {
    document.dispatchEvent(new CustomEvent(`inertia:${name}`, { detail }));
}

function navigate(type: 'initial' | 'visit' | 'history', props: SharedData) {
    fire('navigate', { page: { component: 'Contacts', props }, type });
}

let visits = 0;

/** A request the server answers, for all of the page or a `part` of it, with `props` on screen after it. */
function answer(props: SharedData, part: object = {}, component = 'Contacts') {
    const visit = { id: `visit-${++visits}`, method: 'get', completed: true, only: [], except: [], reset: [], ...part };
    fire('start', { visit });
    fire('success', { page: { component, props }, visitId: visit.id });
    fire('finish', { visit });
}

function finish(method: string) {
    fire('finish', { visit: { method } });
}

const isDark = () => document.documentElement.classList.contains('dark');

beforeAll(() => syncDocumentWithPage());

it('follows the first page, which comes without a request', () => {
    navigate('initial', propsWith('dark'));

    expect(isDark()).toBe(true);
});

it('follows the appearance just saved', () => {
    answer(propsWith('light'));
    answer(propsWith('dark'));

    expect(isDark()).toBe(true);
});

// Back and forward bring a page back with the props it had then, the appearance of before among them.
it('keeps the newest appearance on a page from the history', () => {
    answer(propsWith('dark'));
    navigate('history', propsWith('light', 'en'));

    expect(isDark()).toBe(true);
    expect(document.documentElement.lang).toBe('en');

    answer(propsWith('light'));

    expect(isDark()).toBe(false);
});

// Both carry on the props on screen, which on a page from the history are those of before.
it.each(['only', 'except', 'reset'])(
    'keeps the newest appearance when a page from the history reloads a part (%s)',
    (part) => {
        const before = propsWith('light');
        answer(propsWith('dark'));
        navigate('history', before);
        answer({ ...before }, { [part]: ['contacts'] });

        expect(isDark()).toBe(true);
    },
);

// The session has ended: the server answers with the sign-in page, whole and with nobody signed in.
it('follows another page that answers the reload of a part', () => {
    answer(propsWith('dark'));
    answer({ ...propsWith('dark'), auth: { user: null } } as unknown as SharedData, { only: ['contacts'] }, 'Login');

    expect(isDark()).toBe(false);
});

it('keeps the newest appearance when a page from the history changes its address', () => {
    const before = propsWith('light');
    answer(propsWith('dark'));
    navigate('history', before);
    navigate('visit', before);

    expect(isDark()).toBe(true);
});

// Inertia keeps the object on screen for a prop whose value is the same, so the answer looks like nothing new.
it('follows an appearance saved again on a page from the history that still has it', () => {
    const before = propsWith('light');
    answer(propsWith('dark'));
    navigate('history', before);
    answer({ ...before });

    expect(isDark()).toBe(false);
});

// A prefetched page carries the shared props of before, or belongs to the user who has signed out: after a change none
// of them may be shown.
it('keeps the prefetched pages when nothing changed', () => {
    const flushAll = vi.spyOn(router, 'flushAll');

    finish('get');

    expect(flushAll).not.toHaveBeenCalled();
});

it.each(['post', 'put', 'patch', 'delete'])('forgets the prefetched pages after a change (%s)', (method) => {
    const flushAll = vi.spyOn(router, 'flushAll');

    finish(method);

    expect(flushAll).toHaveBeenCalledOnce();
});
