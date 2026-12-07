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
            header: t('app.notes.title_field'),
            cell: (note) => (
                <div className="min-w-0">
                    <DataTableRowLink href={note.href}>{note.title}</DataTableRowLink>
                    <span className="block text-muted-foreground wrap-anywhere md:hidden">
                        {note.author ?? t('app.notes.unknown_author')}
                    </span>
                </div>
            ),
        },
        {
            id: 'author',
            header: t('app.notes.author'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (note) => note.author ?? t('app.notes.unknown_author'),
        },
        {
            id: 'updated',
            header: t('app.notes.updated'),
            className: 'text-right text-muted-foreground tabular-nums',
            cell: (note) => new Date(note.updated_at).toLocaleDateString(locale),
        },
    ];

    return (
        <>
            <PageHeader
                title={t('app.notes.title')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('app.notes.new')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="notes"
                label={t('app.notes.title')}
                columns={columns}
                rows={notes}
                rowKey={(note) => note.href}
                empty={t('app.notes.empty')}
                query={query}
                pages={pages}
                filters={<DataTableSearch label={t('app.notes.search')} />}
            />
        </>
    );
}

Index.layout = breadcrumb('app.notes.title');
