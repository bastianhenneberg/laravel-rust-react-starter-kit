import { ConfirmDialog } from '@/components/confirm-dialog';
import { DataTable, type DataTableColumn } from '@/components/data-table/data-table';
import { FormActions, FormSection } from '@/components/form-section';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { useTranslation } from '@/lib/i18n';
import { CopyButton } from '@/vendor/mcp-access/frame';
import { type AccountClients, type ListedClient, type PageProps } from '@/wayfinder/pages';
import { router, useForm, usePage } from '@inertiajs/react';
import { useState } from 'react';

// The clients of an account that exists, in a build with OAuth: loaded on its own, only on such a page.
export default function ServiceAccountClientsPart({ account, clients }: PageProps<'service-accounts/Form'>) {
    const { t } = useTranslation();

    if (!account || !clients) {
        return null;
    }

    return (
        <ServiceAccountClients
            section={clients}
            description={t(
                account.locked
                    ? 'app.oauth_clients.hint_locked'
                    : clients.create
                      ? 'app.oauth_clients.hint'
                      : 'app.oauth_clients.hint_without_mcp',
            )}
        />
    );
}

/**
 * A service account's clients, which get tokens with their secret and without a browser. A new secret is shown once,
 * on the page its creation led to, until the administrator says they have it.
 */
function ServiceAccountClients({ section, description }: { section: AccountClients; description: string }) {
    const { t, locale } = useTranslation();
    const flashed = usePage().flash.client_secret;
    const [seen, setSeen] = useState<ListedClient[]>();
    const shown = seen !== section.clients ? flashed : undefined;
    const [creating, setCreating] = useState(false);
    const [rotating, setRotating] = useState<ListedClient | null>(null);
    const [deleting, setDeleting] = useState<ListedClient | null>(null);
    const [processing, setProcessing] = useState(false);

    const visit = (method: 'put' | 'delete', href: string, close: () => void) =>
        router.visit(href, {
            method,
            preserveScroll: true,
            onStart: () => setProcessing(true),
            onFinish: () => {
                setProcessing(false);
                close();
            },
        });

    const columns: DataTableColumn<ListedClient>[] = [
        {
            id: 'name',
            header: t('app.oauth_clients.columns.name'),
            cell: (client) => (
                <div className="min-w-0">
                    <span className="font-medium">{client.name}</span>
                    <code className="block font-mono text-xs break-all text-muted-foreground md:hidden">
                        {client.client_id}
                    </code>
                </div>
            ),
        },
        {
            id: 'client_id',
            header: t('app.oauth_clients.columns.client_id'),
            showFrom: 'md',
            cell: (client) => <code className="font-mono text-xs break-all">{client.client_id}</code>,
        },
        {
            id: 'created_at',
            header: t('app.oauth_clients.columns.created_at'),
            showFrom: 'lg',
            cell: (client) => (
                <span className="text-muted-foreground">{new Date(client.created_at).toLocaleDateString(locale)}</span>
            ),
        },
        {
            id: 'actions',
            header: t('app.oauth_clients.columns.actions'),
            className: 'text-right',
            cell: (client) => (
                <div className="flex flex-wrap justify-end gap-2">
                    {client.rotate && (
                        <Button type="button" variant="outline" size="sm" onClick={() => setRotating(client)}>
                            {t('app.oauth_clients.rotate')}
                        </Button>
                    )}
                    {client.destroy && (
                        <Button type="button" variant="outline" size="sm" onClick={() => setDeleting(client)}>
                            {t('app.oauth_clients.delete')}
                        </Button>
                    )}
                </div>
            ),
        },
    ];

    return (
        <FormSection id="clients" title={t('app.oauth_clients.title')} description={description}>
            {shown && (
                <div className="grid gap-4">
                    <p className="text-sm font-medium">{t('app.oauth_clients.shown_title', { name: shown.name })}</p>
                    <FieldDescription>{t('app.oauth_clients.shown_hint')}</FieldDescription>
                    <dl className="grid gap-3 text-sm">
                        <ShownValue label={t('app.oauth_clients.client_id')} value={shown.client_id} />
                        <ShownValue label={t('app.oauth_clients.secret')} value={shown.secret} />
                        <ShownValue label={t('app.oauth_clients.token_url')} value={shown.token_url} />
                    </dl>
                    <FormActions>
                        <CopyButton text={shown.client_id} label={t('app.oauth_clients.copy_client_id')} />
                        <CopyButton text={shown.secret} label={t('app.oauth_clients.copy_secret')} />
                        <Button type="button" onClick={() => setSeen(section.clients)}>
                            {t('app.oauth_clients.done')}
                        </Button>
                    </FormActions>
                </div>
            )}
            <DataTable
                id="service-account-clients"
                label={t('app.oauth_clients.title')}
                columns={columns}
                rows={section.clients}
                rowKey={(client) => client.client_id}
                empty={t('app.oauth_clients.empty')}
            />
            {section.create && (
                <div>
                    <Button type="button" variant="outline" onClick={() => setCreating(true)}>
                        {t('app.oauth_clients.new')}
                    </Button>
                </div>
            )}
            {section.create && (
                <CreateDialog action={section.create} open={creating} onClose={() => setCreating(false)} />
            )}
            <ConfirmDialog
                open={rotating !== null}
                title={t('app.oauth_clients.rotate_title', { name: rotating?.name ?? '' })}
                description={t('app.oauth_clients.rotate_hint')}
                cancel={t('app.oauth_clients.cancel')}
                confirm={t('app.oauth_clients.rotate_confirm')}
                destructive
                processing={processing}
                onCancel={() => setRotating(null)}
                onConfirm={() => rotating?.rotate && visit('put', rotating.rotate, () => setRotating(null))}
            />
            <ConfirmDialog
                open={deleting !== null}
                title={t('app.oauth_clients.delete_title', { name: deleting?.name ?? '' })}
                description={t('app.oauth_clients.delete_hint')}
                cancel={t('app.oauth_clients.cancel')}
                confirm={t('app.oauth_clients.delete_confirm')}
                destructive
                processing={processing}
                onCancel={() => setDeleting(null)}
                onConfirm={() => deleting?.destroy && visit('delete', deleting.destroy, () => setDeleting(null))}
            />
        </FormSection>
    );
}

function CreateDialog({ action, open, onClose }: { action: string; open: boolean; onClose: () => void }) {
    const { t } = useTranslation();
    const form = useForm({ name: '' });
    // Giving access asks for a confirmation the page's top holds, which the server names when it's missing...
    const confirmation = (form.errors as Record<string, string | undefined>).confirmation;

    function close() {
        form.reset();
        form.clearErrors();
        onClose();
    }

    return (
        <ConfirmDialog
            open={open}
            title={t('app.oauth_clients.create_title')}
            description={t('app.oauth_clients.create_hint')}
            cancel={t('app.oauth_clients.cancel')}
            confirm={t('app.oauth_clients.create')}
            canConfirm={form.data.name.trim() !== ''}
            processing={form.processing}
            onCancel={close}
            onConfirm={() => form.post(action, { preserveScroll: true, onSuccess: close })}
        >
            <Field data-invalid={form.errors.name ? true : undefined}>
                <FieldLabel htmlFor="oauth_client_name">{t('app.oauth_clients.name')}</FieldLabel>
                <Input
                    id="oauth_client_name"
                    required
                    maxLength={100}
                    value={form.data.name}
                    onChange={(event) => form.setData('name', event.target.value)}
                    aria-invalid={form.errors.name ? true : undefined}
                />
                <FieldDescription>{t('app.oauth_clients.name_hint')}</FieldDescription>
                <FieldError>{form.errors.name}</FieldError>
            </Field>
            {confirmation && <FieldError>{confirmation}</FieldError>}
        </ConfirmDialog>
    );
}

function ShownValue({ label, value }: { label: string; value: string }) {
    return (
        <div className="grid gap-1">
            <dt className="text-muted-foreground">{label}</dt>
            <dd>
                <code className="block rounded-md bg-muted p-4 font-mono break-all">{value}</code>
            </dd>
        </div>
    );
}
