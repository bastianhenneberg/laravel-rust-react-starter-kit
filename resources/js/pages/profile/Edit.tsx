import { destroy as destroyProfile, update as updateProfile } from '@/actions/app/http/handlers/profile';
import { update as updateAppearance } from '@/actions/app/http/handlers/profile/appearance';
import { destroy as destroyAvatar } from '@/actions/app/http/handlers/profile/avatar';
import { update as updateLocale } from '@/actions/app/http/handlers/profile/locale';
import {
    destroy as destroyPendingEmail,
    store as storePendingEmail,
} from '@/actions/app/http/handlers/profile/pending_email';
import { ConfirmDialog } from '@/components/confirm-dialog';
import { FormActions, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError, FieldLabel } from '@/components/ui/field';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { UserAvatar } from '@/components/user-avatar';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type Locale } from '@/types';
import { type Appearance, type AuthenticationConfirmation, type PageProps, type Profile } from '@/wayfinder/pages';
import { Form, Link, router, useForm, usePage } from '@inertiajs/react';
import { type ChangeEvent, lazy, Suspense, useRef, useState } from 'react';

// Each only for whom it concerns, and only once needed: together they weighed more than the rest of the page.
const ProfileMcp = lazy(() => import('@/components/profile-mcp'));
const AvatarCropDialog = lazy(() => import('@/components/avatar-crop-dialog'));
const AccessConfirmation = lazy(() =>
    import('@/components/access-confirmation').then(({ AccessConfirmation }) => ({ default: AccessConfirmation })),
);

// Each language by its own name, capitalised as language switchers write them: Deutsch, English, Français. A tag
// the browser can't name, such as `en-u-ca-gregory`, shows as it is rather than taking the page down.
function languageName(locale: Locale) {
    try {
        const name = new Intl.DisplayNames([locale], { type: 'language' }).of(locale) ?? locale;

        return name.charAt(0).toLocaleUpperCase(locale) + name.slice(1);
    } catch {
        return locale;
    }
}

const APPEARANCE_NAMES: Record<Appearance, TranslationKey> = {
    light: 'app.profile.light',
    dark: 'app.profile.dark',
    system: 'app.profile.system',
};
// Every appearance Rust knows, in this order: the record above names each one.
const APPEARANCES = Object.keys(APPEARANCE_NAMES) as Appearance[];

export default function Edit({ profile, security, confirmation, mcp, agents }: PageProps<'profile/Edit'>) {
    const { t } = useTranslation();
    const { locales, localeSwitcher } = usePage().props;

    return (
        <>
            <PageHeader title={t('app.profile.title')} />

            <AvatarSection profile={profile} />

            <DetailsForm
                key={`${profile.email}|${profile.pending_email ?? ''}`}
                profile={profile}
                confirmation={confirmation}
            />

            <FormSection
                title={t('app.profile.security')}
                description={t(mcp ? 'app.profile.security_hint_mcp' : 'app.profile.security_hint')}
            >
                <div>
                    <Button variant="outline" asChild>
                        <Link href={security}>{t('app.profile.security_open')}</Link>
                    </Button>
                </div>
            </FormSection>

            {mcp && (
                <Suspense>
                    <ProfileMcp mcp={mcp} />
                </Suspense>
            )}

            {agents && (
                <FormSection title={t('app.profile.agents')} description={t('app.profile.agents_hint')}>
                    <div>
                        <Button variant="outline" asChild>
                            <Link href={agents}>{t('app.profile.agents_open')}</Link>
                        </Button>
                    </div>
                </FormSection>
            )}

            {localeSwitcher && (
                <Form action={updateLocale()} options={{ preserveScroll: true }}>
                    {({ errors, processing }) => (
                        <FormSection title={t('app.profile.language')} description={t('app.profile.language_hint')}>
                            <Choices
                                name="locale"
                                label={t('app.profile.language')}
                                choices={[null, ...locales].map((locale) => ({
                                    value: locale ?? '',
                                    label: locale ? languageName(locale) : t('app.profile.browser'),
                                }))}
                                checked={profile.locale ?? ''}
                                error={errors.locale}
                            />
                            <SaveButton processing={processing} />
                        </FormSection>
                    )}
                </Form>
            )}

            <Form action={updateAppearance()} options={{ preserveScroll: true }}>
                {({ errors, processing }) => (
                    <FormSection title={t('app.profile.appearance')} description={t('app.profile.appearance_hint')}>
                        <Choices
                            name="appearance"
                            label={t('app.profile.appearance')}
                            choices={APPEARANCES.map((appearance) => ({
                                value: appearance,
                                label: t(APPEARANCE_NAMES[appearance]),
                            }))}
                            checked={profile.appearance}
                            error={errors.appearance}
                        />
                        <SaveButton processing={processing} />
                    </FormSection>
                )}
            </Form>

            <DeleteOwnAccount email={profile.email} confirmation={confirmation} />
        </>
    );
}

// Deleting needs the password confirmed first, apart from the dialog, as confirming reloads the page: asked for once
// someone wants to delete. Typing the address in the dialog keeps a slip of the hand from deleting the account...
function DeleteOwnAccount({ email, confirmation }: { email: string; confirmation: AuthenticationConfirmation }) {
    const { t } = useTranslation();
    const form = useForm({ email: '' });
    const [wanting, setWanting] = useState(false);
    const [asking, setAsking] = useState(false);
    const { errors } = usePage().props;

    return (
        <FormSection title={t('app.profile.delete')} description={t('app.profile.delete_hint')}>
            {wanting && !confirmation.confirmed && (
                <Suspense>
                    <AccessConfirmation confirmation={confirmation} />
                </Suspense>
            )}
            <Field data-invalid={errors.user ? true : undefined}>
                <div>
                    <Button
                        type="button"
                        variant="destructive"
                        onClick={() => (confirmation.confirmed ? setAsking(true) : setWanting(true))}
                    >
                        {t('app.profile.delete')}
                    </Button>
                </div>
                <FieldError>{errors.user}</FieldError>
            </Field>

            <ConfirmDialog
                open={asking}
                title={t('app.profile.delete_title')}
                description={t('app.profile.delete_hint')}
                cancel={t('app.profile.delete_cancel')}
                confirm={t('app.profile.delete_confirm')}
                destructive
                canConfirm={form.data.email.trim().toLowerCase() === email}
                processing={form.processing}
                onCancel={() => {
                    setAsking(false);
                    form.reset();
                }}
                onConfirm={() =>
                    form.delete(destroyProfile().url, { preserveScroll: true, onFinish: () => setAsking(false) })
                }
            >
                <Field data-invalid={form.errors.email ? true : undefined}>
                    <FieldLabel htmlFor="delete_email">{t('app.profile.delete_type', { email })}</FieldLabel>
                    <Input
                        id="delete_email"
                        type="email"
                        autoComplete="off"
                        value={form.data.email}
                        onChange={(event) => form.setData('email', event.target.value)}
                        aria-invalid={form.errors.email ? true : undefined}
                    />
                    <FieldError>{form.errors.email}</FieldError>
                </Field>
            </ConfirmDialog>
        </FormSection>
    );
}

// The rules of `src/http/handlers/profile/avatar.rs`, checked before the upload so a wrong file isn't sent...
const AVATAR_TYPES = ['image/jpeg', 'image/png', 'image/webp'];
const AVATAR_MAX_BYTES = 5 * 1024 * 1024;

function AvatarSection({ profile }: { profile: Profile }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;
    const input = useRef<HTMLInputElement>(null);
    const [chosen, setChosen] = useState<File | null>(null);
    const [problem, setProblem] = useState<string>();
    const [removing, setRemoving] = useState(false);

    async function choose(event: ChangeEvent<HTMLInputElement>) {
        const file = event.target.files?.[0];
        // Choosing the same file again must still open the dialog...
        event.target.value = '';

        if (!file) {
            return;
        }

        if (!AVATAR_TYPES.includes(file.type)) {
            setProblem(t('app.profile.avatar_wrong_type'));
        } else if (file.size > AVATAR_MAX_BYTES) {
            setProblem(t('app.profile.avatar_too_large'));
        } else if (!(await readable(file))) {
            setProblem(t('app.profile.avatar_unreadable'));
        } else {
            setProblem(undefined);
            setChosen(file);
        }
    }

    const error = problem ?? errors.avatar;

    return (
        <FormSection title={t('app.profile.avatar')} description={t('app.profile.avatar_hint')}>
            <Field>
                <div className="flex flex-wrap items-center gap-6">
                    <UserAvatar name={profile.name} src={profile.avatar} large />
                    <div className="flex flex-wrap gap-3">
                        <Button type="button" variant="outline" onClick={() => input.current?.click()}>
                            {t('app.profile.avatar_choose')}
                        </Button>
                        {profile.avatar && (
                            <Button
                                type="button"
                                variant="ghost"
                                disabled={removing}
                                onClick={() =>
                                    router.delete(destroyAvatar(), {
                                        preserveScroll: true,
                                        onStart: () => setRemoving(true),
                                        onFinish: () => setRemoving(false),
                                    })
                                }
                            >
                                {t('app.profile.avatar_remove')}
                            </Button>
                        )}
                    </div>
                </div>
                <input
                    ref={input}
                    type="file"
                    accept={AVATAR_TYPES.join(',')}
                    onChange={choose}
                    className="hidden"
                    aria-hidden="true"
                    tabIndex={-1}
                />
                <FieldError>{error}</FieldError>
            </Field>
            {chosen && (
                <Suspense>
                    <AvatarCropDialog file={chosen} onClose={() => setChosen(null)} />
                </Suspense>
            )}
        </FormSection>
    );
}

async function readable(file: File): Promise<boolean> {
    try {
        (await createImageBitmap(file)).close();

        return true;
    } catch {
        return false;
    }
}

function Choices({
    name,
    label,
    choices,
    checked,
    error,
}: {
    name: string;
    label: string;
    choices: { value: string; label: string }[];
    checked: string;
    error?: string;
}) {
    return (
        <Field data-invalid={error ? true : undefined}>
            <RadioGroup
                name={name}
                defaultValue={checked}
                aria-label={label}
                className="flex flex-wrap gap-x-6 gap-y-3"
            >
                {choices.map((choice) => (
                    <Label key={choice.value} className="font-normal">
                        <RadioGroupItem value={choice.value} />
                        {choice.label}
                    </Label>
                ))}
            </RadioGroup>
            <FieldError>{error}</FieldError>
        </Field>
    );
}

// Keyed by what is saved, so after saving the fields show the address in use again, not the one typed. A new address
// needs the password confirmed first, apart from this form, as confirming reloads the page...
function DetailsForm({ profile, confirmation }: { profile: Profile; confirmation: AuthenticationConfirmation }) {
    const { t } = useTranslation();
    const [email, setEmail] = useState(profile.email);
    const changesEmail = email.trim().toLowerCase() !== profile.email;

    return (
        <>
            {changesEmail && !confirmation.confirmed && (
                <Suspense>
                    <AccessConfirmation confirmation={confirmation} />
                </Suspense>
            )}
            <Form action={updateProfile()} options={{ preserveScroll: true }}>
                {({ errors, processing }) => (
                    <FormSection title={t('app.profile.details')} description={t('app.profile.details_hint')}>
                        <div className="grid gap-7 xl:grid-cols-2">
                            <Field data-invalid={errors.name ? true : undefined}>
                                <FieldLabel htmlFor="name">{t('app.profile.name')}</FieldLabel>
                                <Input
                                    id="name"
                                    name="name"
                                    required
                                    autoComplete="name"
                                    defaultValue={profile.name}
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
                                    autoComplete="email"
                                    value={email}
                                    onChange={(event) => setEmail(event.target.value)}
                                    aria-invalid={errors.email ? true : undefined}
                                />
                                <FieldError>{errors.email}</FieldError>
                            </Field>
                        </div>
                        {changesEmail && !confirmation.confirmed && (
                            <FieldDescription>{t('app.email_change.confirm_first')}</FieldDescription>
                        )}
                        {profile.pending_email && <PendingEmail email={profile.pending_email} />}
                        <SaveButton processing={processing} />
                    </FormSection>
                )}
            </Form>
        </>
    );
}

function PendingEmail({ email }: { email: string }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;

    return (
        <Field>
            <p className="text-sm font-medium">{t('app.email_change.pending_label', { email })}</p>
            <FieldDescription>{t('app.email_change.pending_hint')}</FieldDescription>
            <div className="flex flex-wrap gap-2">
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => router.post(storePendingEmail(), {}, { preserveScroll: true })}
                >
                    {t('app.email_change.resend')}
                </Button>
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => router.delete(destroyPendingEmail(), { preserveScroll: true })}
                >
                    {t('app.email_change.discard')}
                </Button>
            </div>
            <FieldError>{errors.pending_email}</FieldError>
        </Field>
    );
}

function SaveButton({ processing }: { processing: boolean }) {
    const { t } = useTranslation();

    return (
        <FormActions>
            <Button type="submit" disabled={processing}>
                {t('app.profile.save')}
            </Button>
        </FormActions>
    );
}

Edit.layout = breadcrumb('app.profile.title');
