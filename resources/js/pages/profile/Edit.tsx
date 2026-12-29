import { TextField } from '@/components/text-field';
import { destroy as destroyProfile, update as updateProfile } from '@/actions/app/http/handlers/profile';
import { update as updateAppearance } from '@/actions/app/http/handlers/profile/appearance';
import { destroy as destroyAvatar } from '@/actions/app/http/handlers/profile/avatar';
import { update as updateLocale } from '@/actions/app/http/handlers/profile/locale';
import {
    destroy as destroyPendingEmail,
    store as storePendingEmail,
} from '@/actions/app/http/handlers/profile/pending_email';
import { BuildPart } from '@/components/build-part';
import { ConfirmDialog } from '@/components/confirm-dialog';
import { FormActions, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError } from '@/components/ui/field';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { UserAvatar } from '@/components/user-avatar';
import { useShownValues } from '@/hooks/use-shown-values';
import { oneAddress, oneLine } from '@/lib/field-value';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type Locale } from '@/types';
import { type Appearance, type AuthenticationConfirmation, type PageProps, type Profile } from '@/wayfinder/pages';
import { Form, Link, router, useForm, usePage } from '@inertiajs/react';
import { type ChangeEvent, type ComponentRef, lazy, Suspense, useRef, useState } from 'react';

// Each only for whom it concerns, and only once needed: together they weighed more than the rest of the page.
const AvatarCropDialog = lazy(() => import('@/components/avatar-crop-dialog'));
const AccessConfirmation = lazy(() =>
    import('@/components/access-confirmation').then(({ AccessConfirmation }) => ({ default: AccessConfirmation })),
);

// Each language by its own name, capitalized as language switchers write them: Deutsch, English, Français. A tag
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
    light: 'Light',
    dark: 'Dark',
    system: 'Same as the system',
};
// Every appearance Rust knows, in this order: the record above names each one.
const APPEARANCES = Object.keys(APPEARANCE_NAMES) as Appearance[];

export default function Edit(props: PageProps<'profile/Edit'>) {
    const { profile, security, confirmation, delete_hint } = props;
    // Only a build with MCP sends these, and only for who may use it.
    const usesMcp = 'mcp' in props && props.mcp !== undefined;
    const { t } = useTranslation();
    const { locales, localeSwitcher } = usePage().props;

    return (
        <>
            <PageHeader title={t('Profile')} />

            <AvatarSection profile={profile} />

            <DetailsForm
                key={`${profile.email}|${profile.pending_email ?? ''}`}
                profile={profile}
                confirmation={confirmation}
            />

            <FormSection
                title={t('Security')}
                description={t(
                    usesMcp
                        ? "Password, two-factor sign-in, signed-in devices and your account's log. A new password ends your MCP access."
                        : "Password, two-factor sign-in, signed-in devices and your account's log.",
                )}
            >
                <div>
                    <Button variant="outline" asChild>
                        <Link href={security}>{t('Open security')}</Link>
                    </Button>
                </div>
            </FormSection>

            {usesMcp && <BuildPart name="parts/ProfileMcp" props={props} />}

            {'agents' in props && <BuildPart name="parts/ProfileAgents" props={props} />}

            {localeSwitcher && (
                <Form action={updateLocale()} options={{ preserveScroll: true }}>
                    {({ errors, processing }) => (
                        <FormSection title={t('Language')} description={t('Applies on every device you sign in on.')}>
                            <Choices
                                name="locale"
                                label={t('Language')}
                                choices={[null, ...locales].map((locale) => ({
                                    value: locale ?? '',
                                    label: locale ? languageName(locale) : t('Same as the browser'),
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
                    <FormSection title={t('Appearance')} description={t('Applies on every device you sign in on.')}>
                        <Choices
                            name="appearance"
                            label={t('Appearance')}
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

            <DeleteOwnAccount email={profile.email} hint={delete_hint} confirmation={confirmation} />
        </>
    );
}

// Deleting needs the password confirmed first, apart from the dialog, as confirming reloads the page: asked for once
// someone wants to delete. Typing the address in the dialog keeps a slip of the hand from deleting the account.
function DeleteOwnAccount({
    email,
    hint,
    confirmation,
}: {
    email: string;
    hint: string;
    confirmation: AuthenticationConfirmation;
}) {
    const { t } = useTranslation();
    const form = useForm({ email: '' });
    const [wanting, setWanting] = useState(false);
    const [asking, setAsking] = useState(false);
    const { errors } = usePage().props;

    return (
        <FormSection title={t('Delete account')} description={hint}>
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
                        {t('Delete account')}
                    </Button>
                </div>
                <FieldError>{errors.user}</FieldError>
            </Field>

            <ConfirmDialog
                open={asking}
                title={t('Delete your account?')}
                description={hint}
                cancel={t('Cancel')}
                confirm={t('Delete my account')}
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
                <TextField
                    id="delete_email"
                    type="email"
                    label={t('Type :email to confirm.', { email })}
                    autoComplete="off"
                    value={form.data.email}
                    onChange={(event) => form.setData('email', event.target.value)}
                    error={form.errors.email}
                />
            </ConfirmDialog>
        </FormSection>
    );
}

// The rules of `src/http/handlers/profile/avatar.rs`, checked before the upload so a wrong file isn't sent.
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
        // Choosing the same file again must still open the dialog.
        event.target.value = '';

        if (!file) {
            return;
        }

        if (!AVATAR_TYPES.includes(file.type)) {
            setProblem(t('Please choose a JPG, PNG or WebP picture.'));
        } else if (file.size > AVATAR_MAX_BYTES) {
            setProblem(t('The picture may be at most 5 MB.'));
        } else if (!(await readable(file))) {
            setProblem(t("The picture can't be read. Please choose another one."));
        } else {
            setProblem(undefined);
            setChosen(file);
        }
    }

    const error = problem ?? errors.avatar;

    return (
        <FormSection
            title={t('Profile picture')}
            description={t('Shown in the menu and the user list. JPG, PNG or WebP, up to 5 MB.')}
        >
            <Field>
                <div className="flex flex-wrap items-center gap-6">
                    <UserAvatar name={profile.name} src={profile.avatar} large />
                    <div className="flex flex-wrap gap-3">
                        <Button type="button" variant="outline" onClick={() => input.current?.click()}>
                            {t('Choose picture')}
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
                                {t('Remove')}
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
// needs the password confirmed first, apart from this form, as confirming reloads the page and would lose what was
// typed.
function DetailsForm({ profile, confirmation }: { profile: Profile; confirmation: AuthenticationConfirmation }) {
    const { t } = useTranslation();
    const form = useRef<ComponentRef<typeof Form<Record<string, unknown>>>>(null);
    const { shown, values, key } = useShownValues(details(profile), form, (data) => details(data as Details));
    const [email, setEmail] = useState(profile.email);
    const changesEmail = sameAddress(email) !== shown.email;

    return (
        <>
            {changesEmail && !confirmation.confirmed && (
                <Suspense>
                    <AccessConfirmation confirmation={confirmation} />
                </Suspense>
            )}
            <Form
                ref={form}
                action={updateProfile()}
                options={{ preserveScroll: true }}
                transform={(data) => changedDetails(details(data as Details), shown)}
            >
                {({ errors, processing }) => (
                    <FormSection
                        title={t('Personal details')}
                        description={t('Your name and the email address you sign in with.')}
                    >
                        <div className="grid gap-7 xl:grid-cols-2">
                            <TextField
                                key={key('name')}
                                id="name"
                                name="name"
                                label={t('Name')}
                                required
                                autoComplete="name"
                                defaultValue={values.name}
                                error={errors.name}
                            />
                            <TextField
                                id="email"
                                name="email"
                                type="email"
                                label={t('Email address')}
                                required
                                autoComplete="email"
                                value={email}
                                onChange={(event) => setEmail(event.target.value)}
                                error={errors.email}
                            />
                        </div>
                        {changesEmail && !confirmation.confirmed && (
                            <FieldDescription>{t('A new address needs your confirmed password.')}</FieldDescription>
                        )}
                        {profile.pending_email && <PendingEmail email={profile.pending_email} />}
                        <SaveButton processing={processing} />
                    </FormSection>
                )}
            </Form>
        </>
    );
}

type Details = { name: string; email: string };

// The server keeps an address in lower case, so another spelling of it is no change.
const sameAddress = (email: string) => oneAddress(email).toLowerCase();

// As the fields hold them.
const details = ({ name, email }: Details): Details => ({ name: oneLine(name), email: sameAddress(email) });

// Only what its user changed: another name doesn't ask to go back to an address the administration has moved since.
function changedDetails(entered: Details, shown: Details): Partial<Details> {
    return {
        ...(entered.name !== shown.name && { name: entered.name }),
        ...(entered.email !== shown.email && { email: entered.email }),
    };
}

function PendingEmail({ email }: { email: string }) {
    const { t } = useTranslation();
    const { errors } = usePage().props;

    return (
        <Field>
            <p className="text-sm font-medium">{t('Awaiting confirmation: :email', { email })}</p>
            <FieldDescription>
                {t('Until you open the link in the email to that address, you keep signing in with the current one.')}
            </FieldDescription>
            <div className="flex flex-wrap gap-2">
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => router.post(storePendingEmail(), {}, { preserveScroll: true })}
                >
                    {t('Send the link again')}
                </Button>
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    onClick={() => router.delete(destroyPendingEmail(), { preserveScroll: true })}
                >
                    {t('Discard change')}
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
                {t('Save')}
            </Button>
        </FormActions>
    );
}

Edit.layout = breadcrumb('Profile');
