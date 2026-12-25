import { DataTable, type DataTableColumn, DataTableRowLink } from '@/components/data-table/data-table';
import { DataTableSearch } from '@/components/data-table/filters';
import { Link } from '@inertiajs/react';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type ListedNote, type PageProps } from '@/wayfinder/pages';

export default function Index({ notes, pages, query, create }: PageProps<'notes/Index'>) {
    const { t, locale } = useTranslation();

    const columns: DataTableColumn<ListedNote>[] = [
        {
            id: 'title',
            header: t('Title'),
            cell: (note) => (
                <div className="min-w-0">
                    <DataTableRowLink href={note.href}>{note.title}</DataTableRowLink>
                    <span className="block text-muted-foreground wrap-anywhere md:hidden">
                        {note.author ?? t('Unknown')}
                    </span>
                </div>
            ),
        },
        {
            id: 'author',
            header: t('Written by'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (note) => note.author ?? t('Unknown'),
        },
        {
            id: 'updated',
            header: t('Last changed'),
            className: 'text-right text-muted-foreground tabular-nums',
            cell: (note) => new Date(note.updated_at).toLocaleDateString(locale),
        },
    ];

    return (
        <>
            <PageHeader
                title={t('Notes')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('New note')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="notes"
                label={t('Notes')}
                columns={columns}
                rows={notes}
                rowKey={(note) => note.href}
                empty={t('No notes found.')}
                query={query}
                pages={pages}
                filters={<DataTableSearch label={t('Search title or text')} />}
            />
        </>
    );
}

Index.layout = breadcrumb('Notes');
