import { FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { Field, FieldDescription, FieldError } from '@/components/ui/field';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { router, usePage } from '@inertiajs/react';
import { CircleAlert, CircleCheck } from 'lucide-react';
import { useState } from 'react';

const STATE_TEXTS: Record<'untested' | 'working', TranslationKey> = {
    untested: 'Not tested yet: :mailer, sender :from',
    working: 'Working: :mailer, sender :from',
};

export default function Mail({ mail, test_mail }: PageProps<'super-admin/Mail'>) {
    const { t, locale } = useTranslation();
    const { props, flash } = usePage();
    const error = props.errors.mail;
    const [sending, setSending] = useState(false);
    const { state } = mail;

    return (
        <>
            <PageHeader
                title={t('Email')}
                description={t(
                    'Whether this installation sends email. Links to reset a password, to register and to choose a first password need it.',
                )}
            />

            <FormSection
                title={t('app.mail_setup.section')}
                description={t(
                    state.status === 'working'
                        ? 'A test email to you shows whether sending works.'
                        : 'A test email to you shows whether sending works. Until then, resetting a password and registering stay off, and no account can be switched on.',
                )}
            >
                <Field data-invalid={error ? true : undefined}>
                    {state.status === 'missing' ? (
                        <p className="flex items-center gap-2 text-sm">
                            <CircleAlert className="size-4 text-destructive" aria-hidden />
                            {t('No email delivery set up (MAIL_MAILER=log).')}
                        </p>
                    ) : (
                        <div className="grid gap-1 text-sm">
                            <p className="flex items-center gap-2 font-medium">
                                {state.status === 'working' ? (
                                    <CircleCheck className="size-4 text-primary" aria-hidden />
                                ) : (
                                    <CircleAlert className="size-4 text-destructive" aria-hidden />
                                )}
                                {t(STATE_TEXTS[state.status], { mailer: mail.mailer, from: mail.from })}
                            </p>
                            {state.status === 'working' && (
                                <FieldDescription>
                                    {t('Last tested on :date', {
                                        date: new Date(state.tested_at).toLocaleString(locale, {
                                            dateStyle: 'medium',
                                            timeStyle: 'short',
                                        }),
                                    })}
                                </FieldDescription>
                            )}
                            {flash.mail_error && (
                                <FieldDescription className="break-words">
                                    {t('Last attempt:')} {flash.mail_error}
                                </FieldDescription>
                            )}
                        </div>
                    )}
                    <FieldError>{error}</FieldError>
                    {state.status !== 'missing' && (
                        <div>
                            <Button
                                type="button"
                                variant="outline"
                                disabled={sending}
                                onClick={() =>
                                    router.post(test_mail, undefined, {
                                        preserveScroll: true,
                                        onStart: () => setSending(true),
                                        onFinish: () => setSending(false),
                                    })
                                }
                            >
                                {t('Send me a test email')}
                            </Button>
                        </div>
                    )}
                </Field>
            </FormSection>
        </>
    );
}

Mail.layout = breadcrumb('Email');
