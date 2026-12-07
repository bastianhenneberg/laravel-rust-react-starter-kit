import { AccessConfirmation } from '@/components/access-confirmation';
import { FormFooter, FormSection } from '@/components/form-section';
import { ConfirmDialog } from '@/components/confirm-dialog';
import { PageHeader } from '@/components/page-header';
import TextLink from '@/components/text-link';
import { LockedNotice } from '@/components/locked-notice';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import { UserAvatar } from '@/components/user-avatar';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link, router, useForm, usePage } from '@inertiajs/react';
import { McpTokenList } from '@/vendor/mcp-access/components/McpTokens';
import { UserAccess } from '@/vendor/permissions/components/UserAccess';
import { type PageProps, type SuperAdmin, type UserTwoFactor } from '@/wayfinder/pages';
import { lazy, Suspense, useState } from 'react';

// The packages' tables and filters, only on the page of an existing account, which lists its tokens.
const PackageUi = lazy(() => import('@/components/package-ui'));

export default function Form({ user, access, super_admin, confirmation, action, back }: PageProps<'users/Form'>) {
    const { t } = useTranslation();
    const [removing, setRemoving] = useState(false);

    return (
        <>
            <PageHeader
                title={user ? user.name : t('app.users.new')}
                actions={
                    <>
                        {user && !user.verified && <Badge variant="outline">{t('app.users.unverified')}</Badge>}
                        {super_admin?.granted && <Badge variant="secondary">{t('app.users.super_admin')}</Badge>}
                    </>
                }
            />

            {user?.locked && <LockedNotice lacking={user.lacking} tip={t('app.users.locked_tip')} />}

            {!user?.locked && <AccessConfirmation confirmation={confirmation} />}

            <InertiaForm
                action={action}
                method={user ? 'put' : 'post'}
                // An unticked box sends nothing, which the server reads as unchanged, so the form says what is ticked...
                transform={(data) => ({
                    ...data,
                    roles: data.roles ?? [],
                    permissions: data.permissions ?? [],
                    ...(user ? { is_active: 'is_active' in data } : {}),
                })}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    // Looking only, also at the buttons that change the account on their own...
                    <fieldset disabled={user?.locked} className="contents">
                        <FormSection title={t('app.users.account')} description={t('app.users.account_hint')}>
                            <div className="grid gap-7 xl:grid-cols-2">
                                <Field data-invalid={errors.name ? true : undefined}>
                                    <FieldLabel htmlFor="name">{t('app.users.name')}</FieldLabel>
                                    <Input
                                        id="name"
                                        name="name"
                                        required
                                        autoFocus={!user}
                                        defaultValue={user?.name}
                                        aria-invalid={errors.name ? true : undefined}
                                    />
                                    <FieldError>{errors.name}</FieldError>
                                </Field>
                                <Field data-invalid={errors.email ? true : undefined}>
                                    <FieldLabel htmlFor="email">{t('auth.login.email')}</FieldLabel>
                                    <Input
                                        id="email"
                                        name="email"
                                        type="email"
                                        required
                                        defaultValue={user?.email}
                                        aria-invalid={errors.email ? true : undefined}
                                    />
                                    <FieldError>{errors.email}</FieldError>
                                </Field>
                            </div>
                            {user && (
                                <Field data-invalid={errors.is_active ? true : undefined}>
                                    <Field orientation="horizontal">
                                        <Checkbox
                                            id="is_active"
                                            name="is_active"
                                            value="1"
                                            defaultChecked={user.is_active}
                                        />
                                        <FieldLabel htmlFor="is_active">{t('app.users.active')}</FieldLabel>
                                    </Field>
                                    {!user.verified && (
                                        <FieldDescription>
                                            {t(
                                                user.is_active
                                                    ? 'app.users.awaiting_password'
                                                    : 'app.users.unverified_hint',
                                            )}
                                        </FieldDescription>
                                    )}
                                    {user.password_link && (
                                        <div>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() =>
                                                    router.post(user.password_link!, {}, { preserveScroll: true })
                                                }
                                            >
                                                {t('app.users.password_link_send')}
                                            </Button>
                                            <FieldError>{errors.password_link}</FieldError>
                                        </div>
                                    )}
                                    <FieldError>{errors.is_active}</FieldError>
                                </Field>
                            )}
                        </FormSection>

                        {user?.avatar && (
                            <FormSection title={t('app.users.avatar')} description={t('app.users.avatar_hint')}>
                                <div className="flex flex-wrap items-center gap-6">
                                    <UserAvatar name={user.name} src={user.avatar.url} large />
                                    <Button
                                        type="button"
                                        variant="outline"
                                        disabled={removing}
                                        onClick={() =>
                                            user.avatar &&
                                            router.delete(user.avatar.remove, {
                                                preserveScroll: true,
                                                onStart: () => setRemoving(true),
                                                onFinish: () => setRemoving(false),
                                            })
                                        }
                                    >
                                        {t('app.users.avatar_remove')}
                                    </Button>
                                </div>
                            </FormSection>
                        )}

                        {user && <TwoFactorReset name={user.name} twoFactor={user.two_factor} />}

                        {user && (
                            <FormSection title={t('app.users.mcp_tokens')} description={t('app.users.mcp_tokens_hint')}>
                                <Suspense>
                                    <PackageUi>
                                        <McpTokenList tokens={user.mcp_tokens} />
                                    </PackageUi>
                                </Suspense>
                                {user.mcp_log && (
                                    <TextLink href={user.mcp_log} className="w-fit text-sm">
                                        {t('app.users.mcp_log')}
                                    </TextLink>
                                )}
                            </FormSection>
                        )}

                        {user && super_admin && <SuperAdminSwitch name={user.name} switch={super_admin} />}

                        <UserAccess access={access} errors={errors} />

                        <FormFooter>
                            <Button variant="outline" asChild>
                                <Link href={back}>{t('app.users.cancel')}</Link>
                            </Button>
                            {!user?.locked && (
                                <Button type="submit" disabled={processing}>
                                    {t('app.users.save')}
                                </Button>
                            )}
                        </FormFooter>
                    </fieldset>
                )}
            </InertiaForm>

            {user?.destroy && <DeleteUser name={user.name} destroy={user.destroy} />}
        </>
    );
}

// Resetting needs the administrator's confirmed password, then saves on its own, apart from the form around it...
function TwoFactorReset({ name, twoFactor: { since, reset } }: { name: string; twoFactor: UserTwoFactor }) {
    const { t, locale } = useTranslation();
    // Not a field of the dialog, so the page's errors carry it...
    const { errors } = usePage().props;
    const change = useConfirmedChange();

    return (
        <FormSection title={t('app.users.two_factor.section')} description={t('app.users.two_factor.hint')}>
            <Field data-invalid={errors.two_factor ? true : undefined}>
                <p className="text-sm">
                    {since
                        ? t('app.users.two_factor.on', { date: new Date(since).toLocaleDateString(locale) })
                        : t('app.users.two_factor.off')}
                </p>
                {since && !reset && <FieldDescription>{t('app.users.two_factor.own')}</FieldDescription>}
                {reset && (
                    <div>
                        <Button type="button" variant="outline" onClick={change.ask}>
                            {t('app.users.two_factor.reset_button')}
                        </Button>
                    </div>
                )}
                <FieldError>{errors.two_factor}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={t('app.users.two_factor.reset_title', { name })}
                description={t('app.users.two_factor.reset_body', { name })}
                cancel={t('app.users.two_factor.cancel')}
                confirm={t('app.users.two_factor.confirm')}
                destructive
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => reset && change.send('delete', reset)}
            />
        </FormSection>
    );
}

// Switching needs the administrator's confirmed password, then saves on its own, apart from the form around it...
function SuperAdminSwitch({ name, switch: { granted, own, action } }: { name: string; switch: SuperAdmin }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;
    const change = useConfirmedChange();

    return (
        <FormSection title={t('app.users.super_admin')} description={t('app.users.super_admin_hint')}>
            <Field data-invalid={errors.super_admin ? true : undefined}>
                <Field orientation="horizontal">
                    <Switch
                        id="super_admin"
                        checked={granted}
                        disabled={own}
                        onCheckedChange={change.ask}
                        aria-describedby={own ? 'super_admin_own' : undefined}
                    />
                    <FieldLabel htmlFor="super_admin">{t('app.users.super_admin')}</FieldLabel>
                </Field>
                {own && <FieldDescription id="super_admin_own">{t('app.users.super_admin_own')}</FieldDescription>}
                <FieldError>{errors.super_admin}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={t(granted ? 'app.users.super_admin_revoke' : 'app.users.super_admin_grant', { name })}
                description={t(granted ? 'app.users.super_admin_revoke_hint' : 'app.users.super_admin_grant_hint', {
                    name,
                })}
                cancel={t('app.users.cancel')}
                confirm={t('app.users.super_admin_confirm')}
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => change.send(granted ? 'delete' : 'post', action)}
            />
        </FormSection>
    );
}

// Deleting needs the administrator's confirmed password, as at the top of the page, then goes on its own...
function DeleteUser({ name, destroy }: { name: string; destroy: string }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;
    const change = useConfirmedChange();

    return (
        <FormSection title={t('app.users.delete')} description={t('app.users.delete_hint')}>
            <Field data-invalid={errors.user ? true : undefined}>
                <div>
                    <Button type="button" variant="destructive" onClick={change.ask}>
                        {t('app.users.delete')}
                    </Button>
                </div>
                <FieldError>{errors.user}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={t('app.users.delete_title', { name })}
                description={t('app.users.delete_hint')}
                cancel={t('app.users.cancel')}
                confirm={t('app.users.delete_confirm')}
                destructive
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => change.send('delete', destroy)}
            />
        </FormSection>
    );
}

Form.layout = breadcrumb('app.users.title');

// A change made on its own, apart from the form around it, once a dialog confirmed it.
function useConfirmedChange() {
    const form = useForm({});
    const [asking, setAsking] = useState(false);

    return {
        asking,
        processing: form.processing,
        ask: () => setAsking(true),
        cancel: () => setAsking(false),
        send: (method: 'post' | 'delete', url: string) =>
            form[method](url, { preserveScroll: true, onFinish: () => setAsking(false) }),
    };
}
