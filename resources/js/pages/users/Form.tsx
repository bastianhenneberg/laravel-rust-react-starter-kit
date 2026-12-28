import { TextField } from '@/components/text-field';
import { AccessConfirmation } from '@/components/access-confirmation';
import { BuildPart } from '@/components/build-part';
import { FormFooter, FormSection } from '@/components/form-section';
import { ConfirmDialog } from '@/components/confirm-dialog';
import { DeleteSection } from '@/components/delete-section';
import { PageHeader } from '@/components/page-header';
import { LockedNotice } from '@/components/locked-notice';
import { Alert, AlertDescription } from '@/components/ui/alert';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Checkbox } from '@/components/ui/checkbox';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Switch } from '@/components/ui/switch';
import { UserAvatar } from '@/components/user-avatar';
import { useConfirmedChange } from '@/hooks/use-confirmed-change';
import { useShownValues } from '@/hooks/use-shown-values';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { Form as InertiaForm, Link, router, usePage } from '@inertiajs/react';
import { UserAccess } from '@/vendor/permissions/components/UserAccess';
import { type EditedUser, type PageProps, type SuperAdmin, type UserTwoFactor } from '@/wayfinder/pages';
import { RefreshCw } from 'lucide-react';
import { type ComponentRef, useRef, useState } from 'react';

export default function Form(props: PageProps<'users/Form'>) {
    const { user, access, super_admin, confirmation, action, back } = props;
    const { t } = useTranslation();
    // Deleting the account and sending the link answer outside the form below, so their errors come with the page.
    const { errors: pageErrors } = usePage().props;
    const passwordLink = user?.password_link;
    const [removing, setRemoving] = useState(false);
    const form = useRef<ComponentRef<typeof InertiaForm<Record<string, unknown>>>>(null);
    const { shown, values, changedMeanwhile, key } = useShownValues(account(user, access), form, entered, rebase);

    return (
        <>
            <PageHeader
                title={user ? user.name : t('New user')}
                actions={
                    <>
                        {user && !user.verified && <Badge variant="outline">{t('Not verified')}</Badge>}
                        {super_admin?.granted && <Badge variant="secondary">{t('Super admin')}</Badge>}
                    </>
                }
            />

            {user?.locked && (
                <LockedNotice
                    lacking={user.lacking}
                    tip={t(
                        'Tip: give full administrators the Administrator role. It gains every new permission by itself, so they all stay equally strong.',
                    )}
                />
            )}

            {!user?.locked && <AccessConfirmation confirmation={confirmation} />}

            {changedMeanwhile && (
                <Alert>
                    <RefreshCw aria-hidden />
                    <AlertDescription>
                        {t("Someone changed this account meanwhile. What you didn't change shows how it is now.")}
                    </AlertDescription>
                </Alert>
            )}

            <InertiaForm
                ref={form}
                action={action}
                method={user ? 'put' : 'post'}
                // A new account sends everything; an unticked box sends nothing, so the form says what is ticked.
                transform={(data) => (user ? changes(entered(data), shown) : { ...data, ...entered(data).access })}
                className="flex flex-col gap-6"
            >
                {({ errors, processing }) => (
                    // A locked account is for looking only, also at the buttons that change it on their own.
                    <fieldset disabled={user?.locked} className="contents">
                        <FormSection
                            title={t('Account')}
                            description={t('Sign-in details and whether access is active.')}
                        >
                            <div className="grid gap-7 xl:grid-cols-2">
                                <TextField
                                    key={key('name')}
                                    id="name"
                                    name="name"
                                    label={t('Name')}
                                    required
                                    autoFocus={!user}
                                    defaultValue={values.name}
                                    error={errors.name}
                                />
                                <TextField
                                    key={key('email')}
                                    id="email"
                                    name="email"
                                    type="email"
                                    label={t('Email address')}
                                    required
                                    defaultValue={values.email}
                                    error={errors.email}
                                />
                            </div>
                            {user && (
                                <Field data-invalid={errors.is_active ? true : undefined}>
                                    <Field orientation="horizontal">
                                        <Checkbox
                                            key={key('is_active')}
                                            id="is_active"
                                            name="is_active"
                                            value="1"
                                            defaultChecked={values.is_active}
                                        />
                                        <FieldLabel htmlFor="is_active">{t('Active')}</FieldLabel>
                                    </Field>
                                    {!user.verified && (
                                        <FieldDescription>
                                            {t(
                                                user.is_active
                                                    ? 'Activated. Waiting for a password to be chosen through the link in the email.'
                                                    : 'Switched off before a password was chosen. Switching the account on sends the address a new link to choose one. Only then does it count as verified.',
                                            )}
                                        </FieldDescription>
                                    )}
                                    {passwordLink && (
                                        <div>
                                            <Button
                                                type="button"
                                                variant="outline"
                                                size="sm"
                                                onClick={() => router.post(passwordLink, {}, { preserveScroll: true })}
                                            >
                                                {t('Send the link again')}
                                            </Button>
                                        </div>
                                    )}
                                    {/* Outside the button's block, which goes when someone switches the account off. */}
                                    <FieldError>{pageErrors.password_link}</FieldError>
                                    <FieldError>{errors.is_active}</FieldError>
                                </Field>
                            )}
                        </FormSection>

                        {user?.avatar && (
                            <FormSection
                                title={t('Profile picture')}
                                description={t(
                                    "Only the user can upload one. You can remove a picture that doesn't fit.",
                                )}
                            >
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
                                        {t('Remove profile picture')}
                                    </Button>
                                </div>
                            </FormSection>
                        )}

                        {user && <TwoFactorReset name={user.name} twoFactor={user.two_factor} />}

                        {'mcp_tokens' in props && <BuildPart name="parts/UserMcpTokens" props={props} />}

                        {user && super_admin && <SuperAdminSwitch name={user.name} switch={super_admin} />}

                        <UserAccess
                            key={key('access')}
                            access={{
                                ...access,
                                assigned: values.access.roles.map(Number),
                                direct: values.access.permissions,
                            }}
                            errors={errors}
                        />

                        <FormFooter>
                            <Button variant="outline" asChild>
                                <Link href={back}>{t('Cancel')}</Link>
                            </Button>
                            {!user?.locked && (
                                <Button type="submit" disabled={processing}>
                                    {t('Save')}
                                </Button>
                            )}
                        </FormFooter>
                    </fieldset>
                )}
            </InertiaForm>

            {user?.destroy && (
                <DeleteSection
                    title={t('Delete account')}
                    description={user.delete_hint}
                    question={t('Delete “:name”?', { name: user.name })}
                    cancel={t('Cancel')}
                    confirm={t('Delete')}
                    destroy={user.destroy}
                    error={pageErrors.user}
                />
            )}
        </>
    );
}

// Resetting needs the administrator's confirmed password, then saves on its own, apart from the form around it.
function TwoFactorReset({ name, twoFactor: { since, reset } }: { name: string; twoFactor: UserTwoFactor }) {
    const { t, locale } = useTranslation();
    // Not a field of the dialog, so the page's errors carry it.
    const { errors } = usePage().props;
    const change = useConfirmedChange();

    return (
        <FormSection
            title={t('Two-factor sign-in')}
            description={t('If someone lost their phone, reset it here. They set it up again afterwards.')}
        >
            <Field data-invalid={errors.two_factor ? true : undefined}>
                <p className="text-sm">
                    {since ? t('On since :date', { date: new Date(since).toLocaleDateString(locale) }) : t('Off')}
                </p>
                {since && !reset && (
                    <FieldDescription>
                        {t("You can't reset your own account here, only in your profile.")}
                    </FieldDescription>
                )}
                {reset && (
                    <div>
                        <Button type="button" variant="outline" onClick={() => change.ask(true)}>
                            {t('Reset')}
                        </Button>
                    </div>
                )}
                <FieldError>{errors.two_factor}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={t('Reset two-factor sign-in of :name?', { name })}
                description={t(
                    ":name will be signed out on every device and sign in with the password alone until it's set up again. :name gets an email about it.",
                    { name },
                )}
                cancel={t('Cancel')}
                confirm={t('Reset')}
                destructive
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => reset && change.send('delete', reset)}
            />
        </FormSection>
    );
}

// Switching needs the administrator's confirmed password, then saves on its own, apart from the form around it.
function SuperAdminSwitch({ name, switch: { granted, own, action } }: { name: string; switch: SuperAdmin }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;
    const change = useConfirmedChange();

    return (
        <FormSection
            title={t('Super admin')}
            description={t(
                'Super admins manage the modules, design and sign-in of this installation and see every user.',
            )}
        >
            <Field data-invalid={errors.super_admin ? true : undefined}>
                <Field orientation="horizontal">
                    <Switch
                        id="super_admin"
                        checked={granted}
                        disabled={own}
                        onCheckedChange={() => change.ask(true)}
                        aria-describedby={own ? 'super_admin_own' : undefined}
                    />
                    <FieldLabel htmlFor="super_admin">{t('Super admin')}</FieldLabel>
                </Field>
                {own && (
                    <FieldDescription id="super_admin_own">
                        {t('You cannot change your own account here.')}
                    </FieldDescription>
                )}
                <FieldError>{errors.super_admin}</FieldError>
            </Field>

            <ConfirmDialog
                open={change.asking}
                title={t(granted ? 'Take super admin from :name?' : 'Make :name a super admin?', { name })}
                description={t(
                    granted
                        ? ':name will then lose these settings and no longer see other super admins.'
                        : ':name will then be able to change the modules, design and sign-in of this installation and see every user.',
                    {
                        name,
                    },
                )}
                cancel={t('Cancel')}
                confirm={t('Confirm')}
                processing={change.processing}
                onCancel={change.cancel}
                onConfirm={() => change.send(granted ? 'delete' : 'post', action)}
            />
        </FormSection>
    );
}

type Account = {
    name: string;
    email: string;
    is_active: boolean;
    access: { roles: string[]; permissions: string[] };
};

// The account as the form shows it, ids as the boxes send them, in one order to compare.
function account(user: EditedUser | null, access: PageProps<'users/Form'>['access']): Account {
    return {
        name: user?.name ?? '',
        email: user?.email ?? '',
        is_active: user?.is_active ?? false,
        access: { roles: access.assigned.map(String).sort(), permissions: [...access.direct].sort() },
    };
}

// The account as the form's fields hold it now.
function entered(data: Record<string, unknown>): Account {
    const field = (value: unknown) => (typeof value === 'string' ? value : '');
    const list = (value: unknown) => (Array.isArray(value) ? value.map(String).sort() : []);

    return {
        name: field(data.name),
        email: field(data.email),
        is_active: 'is_active' in data,
        access: { roles: list(data.roles), permissions: list(data.permissions) },
    };
}

// Only what the user changed against what the form showed, so what someone else changed meanwhile stays. Roles and
// permissions go with what was shown, against which the server applies what was added and taken away.
function changes(now: Account, shown: Account) {
    const differs = (a: unknown, b: unknown) => JSON.stringify(a) !== JSON.stringify(b);
    const { roles, permissions } = now.access;

    return {
        ...(differs(now.name, shown.name) && { name: now.name }),
        ...(differs(now.email, shown.email) && { email: now.email }),
        ...(differs(now.is_active, shown.is_active) && { is_active: now.is_active }),
        ...(differs(roles, shown.access.roles) && { roles, roles_seen: shown.access.roles }),
        ...(differs(permissions, shown.access.permissions) && {
            permissions,
            permissions_seen: shown.access.permissions,
        }),
    };
}

// Roles and permissions someone ticked or unticked, moved onto those the account holds now: as the server saves them.
const rebase = {
    access: (entered: Account['access'], seen: Account['access'], now: Account['access']) => ({
        roles: moved(entered.roles, seen.roles, now.roles),
        permissions: moved(entered.permissions, seen.permissions, now.permissions),
    }),
};

function moved(entered: string[], seen: string[], now: string[]) {
    const added = entered.filter((item) => !seen.includes(item));
    const kept = now.filter((item) => entered.includes(item) || !seen.includes(item));

    return [...new Set([...kept, ...added])].sort();
}

Form.layout = breadcrumb('Users');
