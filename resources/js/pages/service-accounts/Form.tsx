import { ConfirmDialog } from '@/components/confirm-dialog';
import { AccessConfirmation } from '@/components/access-confirmation';
import { FormFooter, FormSection } from '@/components/form-section';
import { ServiceAccountClients } from '@/components/service-account-clients';
import { PageHeader } from '@/components/page-header';
import TextLink from '@/components/text-link';
import { LockedNotice } from '@/components/locked-notice';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link, router } from '@inertiajs/react';
import { McpTokenList, McpTokensSection } from '@/vendor/mcp-access/components/McpTokens';
import { UserAccess } from '@/vendor/permissions/components/UserAccess';
import { type PageProps } from '@/wayfinder/pages';
import { lazy, Suspense, useState } from 'react';

// The packages' tables and filters, only on the page of an existing account, which lists its tokens.
const PackageUi = lazy(() => import('@/components/package-ui'));

export default function Form({
    account,
    access,
    super_admin,
    confirmation,
    action,
    back,
}: PageProps<'service-accounts/Form'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader
                title={account ? account.name : t('app.service_accounts.new')}
                actions={
                    <>
                        {account && !account.is_active && (
                            <Badge variant="secondary">{t('app.service_accounts.inactive')}</Badge>
                        )}
                        {account?.may_act_as_super_admin && (
                            <Badge variant="secondary">{t('app.service_accounts.super_admin_badge')}</Badge>
                        )}
                    </>
                }
            />

            {account?.locked && <LockedNotice lacking={account.lacking} />}

            {!account?.locked && <AccessConfirmation confirmation={confirmation} />}

            <InertiaForm
                action={action}
                method={account ? 'put' : 'post'}
                // An unticked box sends nothing, which the server reads as unchanged, so the form says what is ticked...
                transform={(data) => ({
                    ...data,
                    is_active: 'is_active' in data,
                    roles: data.roles ?? [],
                    permissions: data.permissions ?? [],
                    ...(super_admin ? { may_act_as_super_admin: 'may_act_as_super_admin' in data } : {}),
                })}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    <fieldset disabled={account?.locked} className="contents">
                        <FormSection
                            title={t('app.service_accounts.account')}
                            description={t('app.service_accounts.account_hint')}
                        >
                            <div className="grid gap-7 xl:grid-cols-2">
                                <Field data-invalid={errors.name ? true : undefined}>
                                    <FieldLabel htmlFor="name">{t('app.service_accounts.name')}</FieldLabel>
                                    <Input
                                        id="name"
                                        name="name"
                                        required
                                        maxLength={255}
                                        autoFocus={!account}
                                        defaultValue={account?.name}
                                        aria-invalid={errors.name ? true : undefined}
                                    />
                                    <FieldError>{errors.name}</FieldError>
                                </Field>
                                <Field data-invalid={errors.description ? true : undefined}>
                                    <FieldLabel htmlFor="description">
                                        {t('app.service_accounts.description')}
                                    </FieldLabel>
                                    <Input
                                        id="description"
                                        name="description"
                                        maxLength={1000}
                                        defaultValue={account?.description ?? ''}
                                        aria-describedby="description_hint"
                                        aria-invalid={errors.description ? true : undefined}
                                    />
                                    <FieldDescription id="description_hint">
                                        {t('app.service_accounts.description_hint')}
                                    </FieldDescription>
                                    <FieldError>{errors.description}</FieldError>
                                </Field>
                            </div>
                            <Field data-invalid={errors.is_active ? true : undefined}>
                                <Field orientation="horizontal">
                                    <Checkbox
                                        id="is_active"
                                        name="is_active"
                                        value="1"
                                        defaultChecked={account?.is_active ?? true}
                                        aria-describedby="is_active_hint"
                                    />
                                    <FieldLabel htmlFor="is_active">{t('app.service_accounts.active')}</FieldLabel>
                                </Field>
                                <FieldDescription id="is_active_hint">
                                    {t('app.service_accounts.active_hint')}
                                </FieldDescription>
                                <FieldError>{errors.is_active}</FieldError>
                            </Field>
                            {super_admin && (
                                <Field data-invalid={errors.may_act_as_super_admin ? true : undefined}>
                                    <Field orientation="horizontal">
                                        <Checkbox
                                            id="may_act_as_super_admin"
                                            name="may_act_as_super_admin"
                                            value="1"
                                            defaultChecked={account?.may_act_as_super_admin}
                                            aria-describedby="may_act_as_super_admin_hint"
                                        />
                                        <FieldLabel htmlFor="may_act_as_super_admin">
                                            {t('app.service_accounts.super_admin')}
                                        </FieldLabel>
                                    </Field>
                                    <FieldDescription id="may_act_as_super_admin_hint">
                                        {t('app.service_accounts.super_admin_hint')}
                                    </FieldDescription>
                                    <FieldError>{errors.may_act_as_super_admin}</FieldError>
                                </Field>
                            )}
                        </FormSection>

                        <UserAccess access={access} errors={errors} />

                        <FormFooter>
                            <Button variant="outline" asChild>
                                <Link href={back}>{t('app.service_accounts.cancel')}</Link>
                            </Button>
                            {!account?.locked && (
                                <Button type="submit" disabled={processing}>
                                    {t('app.service_accounts.save')}
                                </Button>
                            )}
                        </FormFooter>
                    </fieldset>
                )}
            </InertiaForm>

            {account && (
                <Suspense>
                    <PackageUi>
                        {!account.mcp.may_issue ? (
                            <FormSection
                                title={t('app.service_accounts.tokens_title')}
                                description={t(
                                    account.locked
                                        ? 'app.service_accounts.tokens_hint_locked'
                                        : 'app.service_accounts.tokens_hint_without_mcp',
                                )}
                            >
                                <McpTokenList tokens={account.mcp.tokens} />
                            </FormSection>
                        ) : (
                            <McpTokensSection
                                mcp={account.mcp}
                                title={t('app.service_accounts.tokens_title')}
                                description={t('app.service_accounts.tokens_hint')}
                            />
                        )}
                        <ServiceAccountClients
                            section={account.clients}
                            description={t(
                                account.locked
                                    ? 'app.oauth_clients.hint_locked'
                                    : account.clients.create
                                      ? 'app.oauth_clients.hint'
                                      : 'app.oauth_clients.hint_without_mcp',
                            )}
                        />
                    </PackageUi>
                </Suspense>
            )}

            {account?.mcp_log && (
                <TextLink href={account.mcp_log} className="w-fit text-sm">
                    {t('app.service_accounts.log')}
                </TextLink>
            )}

            {account && !account.locked && <DeleteAccount name={account.name} destroy={account.destroy} />}
        </>
    );
}

function DeleteAccount({ name, destroy }: { name: string; destroy: string }) {
    const { t } = useTranslation();
    const [asking, setAsking] = useState(false);
    const [deleting, setDeleting] = useState(false);

    return (
        <FormSection title={t('app.service_accounts.delete')} description={t('app.service_accounts.delete_hint')}>
            <div>
                <Button type="button" variant="destructive" onClick={() => setAsking(true)}>
                    {t('app.service_accounts.delete')}
                </Button>
            </div>
            <ConfirmDialog
                open={asking}
                title={t('app.service_accounts.delete_title', { name })}
                description={t('app.service_accounts.delete_hint')}
                cancel={t('app.service_accounts.cancel')}
                confirm={t('app.service_accounts.delete_confirm')}
                destructive
                processing={deleting}
                onCancel={() => setAsking(false)}
                onConfirm={() =>
                    router.delete(destroy, {
                        onStart: () => setDeleting(true),
                        onFinish: () => {
                            setDeleting(false);
                            setAsking(false);
                        },
                    })
                }
            />
        </FormSection>
    );
}

Form.layout = breadcrumb('app.service_accounts.title');
