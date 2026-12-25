import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import { BuildPart } from '@/components/build-part';

import { locales, setPage, text } from '../page';

// One part for each language: a part once tried stays as it came out for the page's life.
const loads = vi.hoisted(() => ({ de: vi.fn(), en: vi.fn() }));

vi.mock('@/wayfinder/page-modules', () => ({
    pageModules: { 'parts/ProbeDe': loads.de, 'parts/ProbeEn': loads.en },
}));

describe('a part of the page that comes with a feature', () => {
    it('shows nothing in a build without it', () => {
        setPage('en');
        const { container } = render(<BuildPart name="parts/Missing" props={{}} />);

        expect(container.innerHTML).toBe('');
    });

    // Offline, or after a deploy replaced its chunk: the page stays, and a new try loads the page anew, since the
    // browser never asks again for a module whose import failed.
    it.each(locales)('says so when it cannot be loaded, and tries again with the whole page, in %s', async (locale) => {
        setPage(locale);
        loads[locale].mockRejectedValue(new TypeError('Failed to fetch dynamically imported module'));
        vi.spyOn(console, 'error').mockImplementation(() => {});
        const reload = vi.spyOn(window.location, 'reload').mockImplementation(() => {});
        const user = userEvent.setup();
        render(
            <main>
                <h1>Profile</h1>
                <BuildPart name={locale === 'de' ? 'parts/ProbeDe' : 'parts/ProbeEn'} props={{ greeting: 'Hello' }} />
            </main>,
        );

        expect((await screen.findByRole('alert')).textContent).toContain(
            text(locale, "This section couldn't be loaded."),
        );
        screen.getByRole('heading', { name: 'Profile' });

        await user.click(screen.getByRole('button', { name: text(locale, 'Try again') }));

        expect(reload).toHaveBeenCalledOnce();
        reload.mockRestore();
    });
});
