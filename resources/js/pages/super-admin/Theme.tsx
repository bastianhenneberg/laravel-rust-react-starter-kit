import { FormSection } from '@/components/form-section';
import { PageHeader } from '@/components/page-header';
import { Item } from '@/components/ui/item';
import { Label } from '@/components/ui/label';
import { RadioGroup, RadioGroupItem } from '@/components/ui/radio-group';
import { breadcrumb, type TranslationKey, useTranslation } from '@/lib/i18n';
import { type PageProps, type Theme as ThemeName } from '@/wayfinder/pages';
import { router, usePage } from '@inertiajs/react';

const THEME_NAMES: Record<ThemeName, TranslationKey> = {
    standard: 'Standard',
    blue: 'Blue',
    warm: 'Warm',
};

export default function Theme({ choices, action }: PageProps<'super-admin/Theme'>) {
    const { t } = useTranslation();
    const { theme } = usePage().props;

    return (
        <>
            <PageHeader title={t('Theme')} />

            <FormSection
                title={t('Look and feel')}
                description={t('Colors, font and corners of the whole installation. Applies to everyone.')}
            >
                <RadioGroup
                    value={theme}
                    onValueChange={(choice) => router.put(action, { theme: choice }, { preserveScroll: true })}
                    aria-label={t('Theme')}
                >
                    {choices.map((choice) => (
                        <Item key={choice} asChild variant="outline" size="sm">
                            <Label>
                                <RadioGroupItem value={choice} />
                                {t(THEME_NAMES[choice])}
                            </Label>
                        </Item>
                    ))}
                </RadioGroup>
            </FormSection>
        </>
    );
}

Theme.layout = breadcrumb('Theme');
