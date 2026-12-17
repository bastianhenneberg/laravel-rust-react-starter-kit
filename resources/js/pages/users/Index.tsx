import { DataTable, type DataTableColumn, DataTableRowLink } from '@/components/data-table/data-table';
import { DataTableSearch, DataTableSelect } from '@/components/data-table/filters';
import { Link } from '@inertiajs/react';
import { PageHeader } from '@/components/page-header';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { UserAvatar } from '@/components/user-avatar';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type ListedUser, type PageProps } from '@/wayfinder/pages';

export default function Index({ users, pages, query, statuses, roles, create }: PageProps<'users/Index'>) {
    const { t } = useTranslation();

    const status = (user: ListedUser) => {
        if (!user.verified) {
            return (
                <Badge variant="outline">
                    {t(user.is_active ? 'app.users.awaiting_badge' : 'app.users.unverified')}
                </Badge>
            );
        }

        return user.is_active ? (
            <span className="text-muted-foreground">{t('app.users.active')}</span>
        ) : (
            <Badge variant="secondary">{t('app.users.inactive')}</Badge>
        );
    };

    const columns: DataTableColumn<ListedUser>[] = [
        {
            id: 'name',
            header: t('app.users.name'),
            sortable: true,
            cell: (user) => (
                <div className="flex items-center gap-3">
                    <UserAvatar name={user.name} src={user.avatar} />
                    <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                            <DataTableRowLink href={user.href}>{user.name}</DataTableRowLink>
                            {user.is_super_admin && <Badge variant="secondary">{t('app.users.super_admin')}</Badge>}
                            {user.two_factor && <Badge variant="outline">{t('app.users.two_factor.badge')}</Badge>}
                            <span className="md:hidden">{status(user)}</span>
                        </div>
                        <span className="block text-muted-foreground wrap-anywhere md:hidden">
                            {[user.email, ...user.roles].join(' · ')}
                        </span>
                    </div>
                </div>
            ),
        },
        {
            id: 'email',
            header: t('auth.login.email'),
            sortable: true,
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (user) => user.email,
        },
        {
            id: 'roles',
            header: t('app.users.roles'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (user) => user.roles.join(', '),
        },
        {
            id: 'status',
            header: t('app.users.status'),
            showFrom: 'md',
            className: 'text-right',
            cell: status,
        },
    ];

    return (
        <>
            <PageHeader
                title={t('app.users.title')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('app.users.new')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="users"
                label={t('app.users.title')}
                columns={columns}
                rows={users}
                rowKey={(user) => user.href}
                empty={t('app.users.empty')}
                query={query}
                pages={pages}
                filters={
                    <>
                        <DataTableSearch label={t('app.users.search')} />
                        <DataTableSelect
                            name="status"
                            label={t('app.users.status')}
                            options={statuses.map((status) => ({
                                value: status,
                                label: t(status === 'active' ? 'app.users.active' : 'app.users.deactivated'),
                            }))}
                        />
                        <DataTableSelect
                            name="role"
                            label={t('app.users.role')}
                            options={roles.map((role) => ({ value: role.id, label: role.name }))}
                        />
                    </>
                }
            />
        </>
    );
}

Index.layout = breadcrumb('app.users.title');
