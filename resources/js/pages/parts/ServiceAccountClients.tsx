import { TextField } from '@/components/text-field';
import { ConfirmDialog } from '@/components/confirm-dialog';
import { DataTable, type DataTableColumn } from '@/components/data-table/data-table';
import { FormActions, FormSection } from '@/components/form-section';
import { Button } from '@/components/ui/button';
import { FieldDescription, FieldError } from '@/components/ui/field';
import { useConfirmedChange } from '@/hooks/use-confirmed-change';
import { useTranslation } from '@/lib/i18n';
import { CopyButton } from '@/vendor/mcp-access/frame';
import { type AccountClients, type ListedClient, type PageProps } from '@/wayfinder/pages';
import { useForm, usePage } from '@inertiajs/react';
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
                    ? 'Programs that get tokens with a secret, without a browser.'
                    : clients.create
                      ? 'Programs that get tokens with a secret, without a browser, through OAuth’s client credentials. You confirm your access first, and a secret is shown only once.'
                      : 'Programs that get tokens with a secret, without a browser. Only someone who may use MCP themselves creates one or gives it a new secret.',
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
    const rotation = useConfirmedChange<ListedClient>();
    const removal = useConfirmedChange<ListedClient>();

    const columns: DataTableColumn<ListedClient>[] = [
        {
            id: 'name',
            header: t('Name'),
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
            header: t('Client ID'),
            showFrom: 'md',
            cell: (client) => <code className="font-mono text-xs break-all">{client.client_id}</code>,
        },
        {
            id: 'created_at',
            header: t('Created'),
            showFrom: 'lg',
            cell: (client) => (
                <span className="text-muted-foreground">{new Date(client.created_at).toLocaleDateString(locale)}</span>
            ),
        },
        {
            id: 'actions',
            header: t('Actions'),
            className: 'text-right',
            cell: (client) => (
                <div className="flex flex-wrap justify-end gap-2">
                    {client.rotate && (
                        <Button type="button" variant="outline" size="sm" onClick={() => rotation.ask(client)}>
                            {t('New secret')}
                        </Button>
                    )}
                    {client.destroy && (
                        <Button type="button" variant="outline" size="sm" onClick={() => removal.ask(client)}>
                            {t('Delete')}
                        </Button>
                    )}
                </div>
            ),
        },
    ];

    return (
        <FormSection id="clients" title={t('Clients')} description={description}>
            {shown && (
                <div className="grid gap-4">
                    <p className="text-sm font-medium">{t('The secret of “:name”', { name: shown.name })}</p>
                    <FieldDescription>
                        {t('Copy it now: it is shown only this once. Whoever holds it acts as this service account.')}
                    </FieldDescription>
                    <dl className="grid gap-3 text-sm">
                        <ShownValue label={t('Client ID')} value={shown.client_id} />
                        <ShownValue label={t('Secret')} value={shown.secret} />
                        <ShownValue label={t('Token endpoint')} value={shown.token_url} />
                    </dl>
                    <FormActions>
                        <CopyButton text={shown.client_id} label={t('Copy client ID')} />
                        <CopyButton text={shown.secret} label={t('Copy secret')} />
                        <Button type="button" onClick={() => setSeen(section.clients)}>
                            {t('Done')}
                        </Button>
                    </FormActions>
                </div>
            )}
            <DataTable
                id="service-account-clients"
                label={t('Clients')}
                columns={columns}
                rows={section.clients}
                rowKey={(client) => client.client_id}
                empty={t('No clients yet.')}
            />
            {section.create && (
                <div>
                    <Button type="button" variant="outline" onClick={() => setCreating(true)}>
                        {t('New client')}
                    </Button>
                </div>
            )}
            {section.create && (
                <CreateDialog action={section.create} open={creating} onClose={() => setCreating(false)} />
            )}
            <ConfirmDialog
                open={rotation.asking}
                title={t('New secret for “:name”?', { name: rotation.subject?.name ?? '' })}
                description={t('The old secret and the token it got stop working at once.')}
                cancel={t('Cancel')}
                confirm={t('Create new secret')}
                destructive
                processing={rotation.processing}
                onCancel={rotation.cancel}
                onConfirm={() => rotation.subject?.rotate && rotation.send('put', rotation.subject.rotate)}
            />
            <ConfirmDialog
                open={removal.asking}
                title={t('Delete “:name”?', { name: removal.subject?.name ?? '' })}
                description={t('It gets no more tokens, and its token stops working at once.')}
                cancel={t('Cancel')}
                confirm={t('Delete')}
                destructive
                processing={removal.processing}
                onCancel={removal.cancel}
                onConfirm={() => removal.subject?.destroy && removal.send('delete', removal.subject.destroy)}
            />
        </FormSection>
    );
}

function CreateDialog({ action, open, onClose }: { action: string; open: boolean; onClose: () => void }) {
    const { t } = useTranslation();
    const form = useForm({ name: '' });
    // Giving access asks for a confirmation the page's top holds, which the server names when it's missing.
    const confirmation = (form.errors as Record<string, string | undefined>).confirmation;

    function close() {
        form.reset();
        form.clearErrors();
        onClose();
    }

    return (
        <ConfirmDialog
            open={open}
            title={t('New client')}
            description={t(
                'The program asks for its tokens at the token endpoint with the client ID and the secret. Each token works for an hour, for what this service account may do.',
            )}
            cancel={t('Cancel')}
            confirm={t('Create')}
            canConfirm={form.data.name.trim() !== ''}
            processing={form.processing}
            onCancel={close}
            onConfirm={() => form.post(action, { preserveScroll: true, onSuccess: close })}
        >
            <TextField
                id="oauth_client_name"
                label={t('Name')}
                hint={t('Which program uses it, such as “Nightly import”.')}
                required
                maxLength={100}
                value={form.data.name}
                onChange={(event) => form.setData('name', event.target.value)}
                error={form.errors.name}
            />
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
