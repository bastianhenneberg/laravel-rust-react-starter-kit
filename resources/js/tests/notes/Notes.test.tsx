import { type TranslationKey } from '@/lib/i18n';
import { locales, setPage, text } from '@/tests/page';
import { router } from '@inertiajs/react';
import { render, screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vite-plus/test';

import Form from '@/pages/notes/Form';
import Index from '@/pages/notes/Index';
import { type ListedNote, type PageProps } from '@/wayfinder/pages';

const shopping: ListedNote = {
    title: 'Einkauf',
    author: 'Olga',
    updated_at: '2026-12-07T10:00:00Z',
    href: '/notes/1/edit',
};

const list: PageProps<'notes/Index'> = {
    notes: [shopping, { ...shopping, title: 'Urlaub', author: null, href: '/notes/2/edit' }],
    pages: { current: 1, last: 1, total: 2, previous: null, next: null },
    query: { search: null },
    create: '/notes/create',
};

const destroy = vi.spyOn(router, 'delete');

describe.each(locales)('notes (%s)', (locale) => {
    const t = (key: TranslationKey, replace?: Record<string, string>) => text(locale, key, replace);

    it('lists the notes with their authors, a gone one named as such', () => {
        setPage(locale);
        render(<Index {...list} />);

        const table = screen.getByRole('table', { name: t('Notes') });
        expect(within(table).getByRole('link', { name: 'Einkauf' }).getAttribute('href')).toBe(shopping.href);
        expect(within(table).getAllByText('Olga').length).toBeGreaterThan(0);
        expect(within(table).getAllByText(t('Unknown')).length).toBeGreaterThan(0);
        expect(screen.getByRole('link', { name: t('New note') }).getAttribute('href')).toBe(list.create);
        expect(screen.getByLabelText(t('Search title or text'))).toBeTruthy();
    });

    it('says when no note matches', () => {
        setPage(locale);
        render(<Index {...list} notes={[]} />);

        expect(screen.getByText(t('No notes found.'))).toBeTruthy();
    });

    it('writes a new note without a way to delete it', () => {
        setPage(locale);
        render(<Form note={null} action="/notes" back="/notes" />);

        expect(screen.getByRole('heading', { name: t('New note') })).toBeTruthy();
        expect(screen.getByLabelText(t('Title'))).toBeTruthy();
        expect(screen.getByLabelText(t('Text'))).toBeTruthy();
        expect(screen.getByRole('button', { name: t('Save') })).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('Delete note') })).toBeNull();
    });

    it('deletes a note only after asking', async () => {
        setPage(locale);
        const user = userEvent.setup();
        render(
            <Form note={{ title: 'Einkauf', body: 'Milch', destroy: '/notes/1' }} action="/notes/1" back="/notes" />,
        );

        expect((screen.getByLabelText(t('Text')) as HTMLTextAreaElement).value).toBe('Milch');
        await user.click(screen.getByRole('button', { name: t('Delete note') }));
        const dialog = screen.getByRole('alertdialog', { name: t('Delete “:title”?', { title: 'Einkauf' }) });
        expect(destroy).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('Delete') }));

        expect(destroy).toHaveBeenCalledWith('/notes/1', expect.anything());
    });
});
