import { DataTable, type DataTableColumn, DataTableRowLink } from '@/components/data-table/data-table';
import { DataTableSearch, DataTableSelect } from '@/components/data-table/filters';
import { Link } from '@inertiajs/react';
import { PageHeader } from '@/components/page-header';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type ListedAccount, type PageProps } from '@/wayfinder/pages';

export default function Index({ accounts, pages, query, statuses, create }: PageProps<'service-accounts/Index'>) {
    const { t, locale } = useTranslation();

    const columns: DataTableColumn<ListedAccount>[] = [
        {
            id: 'name',
            header: t('Name'),
            sortable: true,
            cell: (account) => (
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                        <DataTableRowLink href={account.href}>{account.name}</DataTableRowLink>
                        {account.may_act_as_super_admin && <Badge variant="secondary">{t('Super admin')}</Badge>}
                    </div>
                    {account.description && (
                        <span className="block text-muted-foreground wrap-anywhere">{account.description}</span>
                    )}
                    <span className="block text-muted-foreground wrap-anywhere md:hidden">
                        {account.roles.join(' · ')}
                    </span>
                </div>
            ),
        },
        {
            id: 'roles',
            header: t('Roles'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (account) => account.roles.join(', '),
        },
        {
            id: 'tokens',
            header: t('Tokens'),
            showFrom: 'md',
            className: 'text-muted-foreground tabular-nums',
            cell: (account) => account.tokens,
        },
        {
            id: 'last_used',
            header: t('Last used'),
            showFrom: 'lg',
            className: 'text-muted-foreground',
            cell: (account) =>
                account.last_used_at ? new Date(account.last_used_at).toLocaleDateString(locale) : t('Never'),
        },
        {
            id: 'status',
            header: t('Status'),
            className: 'text-right',
            cell: (account) =>
                account.is_active ? (
                    <span className="text-muted-foreground">{t('Active')}</span>
                ) : (
                    <Badge variant="secondary">{t('Deactivated')}</Badge>
                ),
        },
    ];

    return (
        <>
            <PageHeader
                title={t('Service accounts')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('New service account')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="service-accounts"
                label={t('Service accounts')}
                columns={columns}
                rows={accounts}
                rowKey={(account) => account.href}
                empty={t('No service accounts found.')}
                query={query}
                pages={pages}
                filters={
                    <>
                        <DataTableSearch label={t('Search name or description')} />
                        <DataTableSelect
                            name="status"
                            label={t('Status')}
                            options={statuses.map((status) => ({
                                value: status,
                                label: t(status === 'active' ? 'Active' : 'Deactivated'),
                            }))}
                        />
                    </>
                }
            />
        </>
    );
}

Index.layout = breadcrumb('Service accounts');
