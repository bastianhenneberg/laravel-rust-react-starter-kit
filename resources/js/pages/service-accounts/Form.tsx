import { TextField } from '@/components/text-field';
import { BuildPart } from '@/components/build-part';
import { DeleteSection } from '@/components/delete-section';
import { AccessConfirmation } from '@/components/access-confirmation';
import { FormFooter, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import TextLink from '@/components/text-link';
import { LockedNotice } from '@/components/locked-notice';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link } from '@inertiajs/react';
import { McpTokenList, McpTokensSection } from '@/vendor/mcp-access/components/McpTokens';
import { UserAccess } from '@/vendor/permissions/components/UserAccess';
import { type PageProps } from '@/wayfinder/pages';
import { lazy, Suspense } from 'react';

// The packages' tables and filters, only on the page of an existing account, which lists its tokens.
const PackageUi = lazy(() => import('@/components/package-ui'));

export default function Form(props: PageProps<'service-accounts/Form'>) {
    const { account, access, super_admin, confirmation, action, back } = props;
    const { t } = useTranslation();

    return (
        <>
            <PageHeader
                title={account ? account.name : t('New service account')}
                actions={
                    <>
                        {account && !account.is_active && <Badge variant="secondary">{t('Deactivated')}</Badge>}
                        {account?.may_act_as_super_admin && <Badge variant="secondary">{t('Super admin')}</Badge>}
                    </>
                }
            />

            {account?.locked && <LockedNotice lacking={account.lacking} />}

            {!account?.locked && <AccessConfirmation confirmation={confirmation} />}

            <InertiaForm
                action={action}
                method={account ? 'put' : 'post'}
                // An unticked box sends nothing, which the server reads as unchanged, so the form says what is ticked.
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
                            title={t('Service account')}
                            description={t(
                                'An account for programs that work only through MCP tokens. It never signs in in the browser.',
                            )}
                        >
                            <div className="grid gap-7 xl:grid-cols-2">
                                <TextField
                                    id="name"
                                    name="name"
                                    label={t('Name')}
                                    required
                                    maxLength={255}
                                    autoFocus={!account}
                                    defaultValue={account?.name}
                                    error={errors.name}
                                />
                                <TextField
                                    id="description"
                                    name="description"
                                    label={t('Description')}
                                    hint={t('What the account is for, such as which program uses its tokens.')}
                                    maxLength={1000}
                                    defaultValue={account?.description ?? ''}
                                    error={errors.description}
                                />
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
                                    <FieldLabel htmlFor="is_active">{t('Active')}</FieldLabel>
                                </Field>
                                <FieldDescription id="is_active_hint">
                                    {t('Switched off, none of its tokens works.')}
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
                                            {t('May act as super admin')}
                                        </FieldLabel>
                                    </Field>
                                    <FieldDescription id="may_act_as_super_admin_hint">
                                        {t(
                                            'Only a super admin sets this. Even then a token acts as one only when its Super admin area was ticked.',
                                        )}
                                    </FieldDescription>
                                    <FieldError>{errors.may_act_as_super_admin}</FieldError>
                                </Field>
                            )}
                        </FormSection>

                        <UserAccess access={access} errors={errors} />

                        <FormFooter>
                            <Button variant="outline" asChild>
                                <Link href={back}>{t('Cancel')}</Link>
                            </Button>
                            {!account?.locked && (
                                <Button type="submit" disabled={processing}>
                                    {t('Save')}
                                </Button>
                            )}
                        </FormFooter>
                    </fieldset>
                )}
            </InertiaForm>

            {account && (
                <Suspense>
                    <PackageUi>
                        {!account.mcp.may_issue || account.mcp.areas.length === 0 ? (
                            <FormSection
                                title={t('MCP tokens')}
                                description={t(
                                    account.locked
                                        ? 'This service account’s tokens.'
                                        : !account.mcp.may_issue
                                          ? 'This service account’s tokens. Only someone who may use MCP themselves creates a new one.'
                                          : 'This service account’s tokens. Its roles and permissions open no MCP area, so a token would reach nothing: give it a role or a permission in an area first.',
                                )}
                            >
                                <McpTokenList tokens={account.mcp.tokens} />
                            </FormSection>
                        ) : (
                            <McpTokensSection
                                mcp={account.mcp}
                                title={t('MCP tokens')}
                                description={t(
                                    'This service account’s tokens. You confirm a new token with your own password, and it is shown only once.',
                                )}
                            />
                        )}
                    </PackageUi>
                </Suspense>
            )}

            {'clients' in props && <BuildPart name="parts/ServiceAccountClients" props={props} />}

            {account?.mcp_log && (
                <FormSection title={t('Log')} description={t('What this account did through MCP, action by action.')}>
                    <TextLink href={account.mcp_log} className="w-fit text-sm">
                        {t('This service account’s log')}
                    </TextLink>
                </FormSection>
            )}

            {account && !account.locked && (
                <DeleteSection
                    title={t('Delete service account')}
                    description={t('Its tokens stop working at once. The log keeps its name.')}
                    question={t('Delete “:name”?', { name: account.name })}
                    cancel={t('Cancel')}
                    confirm={t('Delete')}
                    destroy={account.destroy}
                />
            )}
        </>
    );
}

Form.layout = breadcrumb('Service accounts');
