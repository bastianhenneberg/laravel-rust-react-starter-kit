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
            return <Badge variant="outline">{t(user.is_active ? 'Awaiting password' : 'Not verified')}</Badge>;
        }

        return user.is_active ? (
            <span className="text-muted-foreground">{t('Active')}</span>
        ) : (
            <Badge variant="secondary">{t('deactivated')}</Badge>
        );
    };

    const columns: DataTableColumn<ListedUser>[] = [
        {
            id: 'name',
            header: t('Name'),
            sortable: true,
            cell: (user) => (
                <div className="flex items-center gap-3">
                    <UserAvatar name={user.name} src={user.avatar} />
                    <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-2">
                            <DataTableRowLink href={user.href}>{user.name}</DataTableRowLink>
                            {user.is_super_admin && <Badge variant="secondary">{t('Super admin')}</Badge>}
                            {user.two_factor && <Badge variant="outline">{t('2FA')}</Badge>}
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
            header: t('Email address'),
            sortable: true,
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (user) => user.email,
        },
        {
            id: 'roles',
            header: t('Roles'),
            showFrom: 'md',
            className: 'text-muted-foreground',
            cell: (user) => user.roles.join(', '),
        },
        {
            id: 'status',
            header: t('Status'),
            showFrom: 'md',
            className: 'text-right',
            cell: status,
        },
    ];

    return (
        <>
            <PageHeader
                title={t('Users')}
                actions={
                    <Button asChild>
                        <Link href={create}>{t('New user')}</Link>
                    </Button>
                }
            />

            <DataTable
                id="users"
                label={t('Users')}
                columns={columns}
                rows={users}
                rowKey={(user) => user.href}
                empty={t('No users found.')}
                query={query}
                pages={pages}
                filters={
                    <>
                        <DataTableSearch label={t('Search name or email')} />
                        <DataTableSelect
                            name="status"
                            label={t('Status')}
                            options={statuses.map((status) => ({
                                value: status,
                                label: t(status === 'active' ? 'Active' : 'Deactivated'),
                            }))}
                        />
                        <DataTableSelect
                            name="role"
                            label={t('Role')}
                            options={roles.map((role) => ({ value: role.id, label: role.name }))}
                        />
                    </>
                }
            />
        </>
    );
}

Index.layout = breadcrumb('Users');
