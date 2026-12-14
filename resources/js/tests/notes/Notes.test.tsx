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
    const t = (key: string, replace?: Record<string, string>) => text(locale, `app.notes.${key}`, replace);

    it('lists the notes with their authors, a gone one named as such', () => {
        setPage(locale);
        render(<Index {...list} />);

        const table = screen.getByRole('table', { name: t('title') });
        expect(within(table).getByRole('link', { name: 'Einkauf' }).getAttribute('href')).toBe(shopping.href);
        expect(within(table).getAllByText('Olga').length).toBeGreaterThan(0);
        expect(within(table).getAllByText(t('unknown_author')).length).toBeGreaterThan(0);
        expect(screen.getByRole('link', { name: t('new') }).getAttribute('href')).toBe(list.create);
        expect(screen.getByLabelText(t('search'))).toBeTruthy();
    });

    it('says when no note matches', () => {
        setPage(locale);
        render(<Index {...list} notes={[]} />);

        expect(screen.getByText(t('empty'))).toBeTruthy();
    });

    it('writes a new note without a way to delete it', () => {
        setPage(locale);
        render(<Form note={null} action="/notes" back="/notes" />);

        expect(screen.getByRole('heading', { name: t('new') })).toBeTruthy();
        expect(screen.getByLabelText(t('title_field'))).toBeTruthy();
        expect(screen.getByLabelText(t('body'))).toBeTruthy();
        expect(screen.getByRole('button', { name: t('save') })).toBeTruthy();
        expect(screen.queryByRole('button', { name: t('delete') })).toBeNull();
    });

    it('deletes a note only after asking', async () => {
        setPage(locale);
        const user = userEvent.setup();
        render(
            <Form note={{ title: 'Einkauf', body: 'Milch', destroy: '/notes/1' }} action="/notes/1" back="/notes" />,
        );

        expect((screen.getByLabelText(t('body')) as HTMLTextAreaElement).value).toBe('Milch');
        await user.click(screen.getByRole('button', { name: t('delete') }));
        const dialog = screen.getByRole('alertdialog', { name: t('delete_title', { title: 'Einkauf' }) });
        expect(destroy).not.toHaveBeenCalled();

        await user.click(within(dialog).getByRole('button', { name: t('delete_confirm') }));

        expect(destroy).toHaveBeenCalledWith('/notes/1', expect.anything());
    });
});
