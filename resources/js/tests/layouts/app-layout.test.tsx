import AppLayout from '@/layouts/app-layout';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vite-plus/test';

import { setPage } from '../page';

function renderPage(props: Record<string, unknown>) {
    setPage('de', {
        auth: { user: { name: 'Ada', email: 'ada@example.com', avatar: null } },
        navigation: [],
        administration: null,
        sidebar_open: true,
        ...props,
    });
    render(
        <AppLayout>
            <p>Letzte Zeile</p>
        </AppLayout>,
    );

    return screen.getByText('Letzte Zeile').parentElement;
}

describe('AppLayout', () => {
    it('keeps no extra room without a switched-on module', () => {
        expect(renderPage({ modules: [] })?.className).not.toMatch(/(^| )pb-\[/);
    });
});
