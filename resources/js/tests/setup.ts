import { router } from '@inertiajs/react';
import { cleanup, configure } from '@testing-library/react';
import { afterEach, vi } from 'vite-plus/test';

// Pages read their props through usePage, which a test hands in; the document head belongs to the
// app around them. Every visit, a form's included, goes through the one router, which a test
// watches instead of reaching a server.
vi.mock('@inertiajs/react', async (importOriginal) => ({
    ...(await importOriginal<typeof import('@inertiajs/react')>()),
    Head: () => null,
    usePage: vi.fn(),
    setLayoutProps: vi.fn(),
}));

for (const method of ['visit', 'get', 'post', 'put', 'patch', 'delete', 'reload'] as const) {
    vi.spyOn(router, method).mockImplementation(() => undefined);
}

// `findBy…` and `waitFor` give up after a second, but the first import of a part loaded with `lazy()` takes as long as
// the machine needs. The limit ends a test that hangs; it doesn't time the import. `testTimeout` in vite.config.ts
// leaves room for it.
configure({ asyncUtilTimeout: 10_000 });

afterEach(cleanup);
