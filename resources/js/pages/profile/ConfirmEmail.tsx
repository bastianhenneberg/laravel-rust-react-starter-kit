import { TextField } from '@/components/text-field';
import { edit } from '@/actions/app/http/handlers/profile';
import { FormActions, FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Button } from '@/components/ui/button';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { Form, Link } from '@inertiajs/react';

// `action` is the signed link from the mail, which only the server can sign.
export default function ConfirmEmail({ email, action }: PageProps<'profile/ConfirmEmail'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('Confirm new address')} />

            <Form action={action} method="put">
                {({ errors, processing }) => (
                    <FormSection
                        title={t('New address')}
                        description={t('Once confirmed, you sign in with this address; the current one stops working.')}
                    >
                        <TextField
                            id="email"
                            type="email"
                            label={t('Email address')}
                            value={email}
                            readOnly
                            error={errors.email}
                        />
                        <FormActions>
                            <Button variant="outline" asChild>
                                <Link href={edit.url()}>{t('Back to profile')}</Link>
                            </Button>
                            <Button type="submit" disabled={processing}>
                                {t('Confirm address')}
                            </Button>
                        </FormActions>
                    </FormSection>
                )}
            </Form>
        </>
    );
}

ConfirmEmail.layout = breadcrumb('Profile');
