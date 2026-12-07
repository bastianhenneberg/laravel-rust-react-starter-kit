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
            header: t('app.service_accounts.name'),
            sortable: true,
            cell: (account) => (
                <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                        <DataTableRowLink href={account.href}>{account.name}</DataTableRowLink>
                        {account.may_act_as_super_admin && (
                            <Badge variant="secondary">{t('app.service_accounts.super_admin_badge')}</Badge>
                        )}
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
            header: t('app.service_accounts.roles'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (account) => account.roles.join(', '),
        },
        {
            id: 'tokens',
            header: t('app.service_accounts.tokens'),
            showFrom: 'md',
            className: 'text-muted-foreground tabular-nums',
            cell: (account) => account.tokens,
        },
        {
            id: 'last_used',
            header: t('app.service_accounts.last_used'),
            showFrom: 'lg',
            className: 'text-muted-foreground',
            cell: (account) =>
                account.last_used_at
                    ? new Date(account.last_used_at).toLocaleDateString(locale)
                    : t('app.service_accounts.never_used'),
        },
        {
            id: 'status',
            header: t('app.service_accounts.status'),
            className: 'text-right',
            cell: (account) =>
                account.is_active ? (
                    <span className="text-muted-foreground">{t('app.service_accounts.active')}</span>
                ) : (
                    <Badge variant="secondary">{t('app.service_accounts.inactive')}</Badge>
                ),
        },
    ];

    return (
        <>
            <PageHeader
                title={t('app.service_accounts.title')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('app.service_accounts.new')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="service-accounts"
                label={t('app.service_accounts.title')}
                columns={columns}
                rows={accounts}
                rowKey={(account) => account.href}
                empty={t('app.service_accounts.empty')}
                query={query}
                pages={pages}
                filters={
                    <>
                        <DataTableSearch label={t('app.service_accounts.search')} />
                        <DataTableSelect
                            name="status"
                            label={t('app.service_accounts.status')}
                            options={statuses.map((status) => ({
                                value: status,
                                label: t(
                                    status === 'active'
                                        ? 'app.service_accounts.active'
                                        : 'app.service_accounts.inactive',
                                ),
                            }))}
                        />
                    </>
                }
            />
        </>
    );
}

Index.layout = breadcrumb('app.service_accounts.title');
