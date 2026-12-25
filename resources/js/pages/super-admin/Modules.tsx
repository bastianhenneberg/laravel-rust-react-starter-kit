import { FormSection } from '@/components/form-section';
import { NavIcon } from '@/components/nav-icon';
import { PageHeader } from '@/components/page-header';
import TextLink from '@/components/text-link';
import { Field, FieldLabel } from '@/components/ui/field';
import { Item, ItemActions, ItemContent, ItemGroup, ItemMedia, ItemTitle } from '@/components/ui/item';
import { Switch } from '@/components/ui/switch';
import { breadcrumb, useTranslation } from '@/lib/i18n';
import { type PageProps } from '@/wayfinder/pages';
import { router } from '@inertiajs/react';
import { type ComponentProps } from 'react';

export default function Modules({ modules, devtools, monitoring }: PageProps<'super-admin/Modules'>) {
    const { t } = useTranslation();

    return (
        <>
            <PageHeader title={t('Modules')} />

            <FormSection
                title={t("This installation's modules")}
                description={t(
                    'Switch the modules of this installation on and off. A switched-off module is gone for everyone.',
                )}
            >
                <ItemGroup>
                    {modules.map((module) => (
                        <Item key={module.name} asChild variant="outline" size="sm" role="listitem">
                            <label>
                                <ItemMedia>
                                    <NavIcon name={module.icon} className="size-5 text-muted-foreground" />
                                </ItemMedia>
                                <ItemContent>
                                    <ItemTitle>{module.title}</ItemTitle>
                                </ItemContent>
                                <ItemActions>
                                    <StateSwitch
                                        checked={module.enabled}
                                        onCheckedChange={(enabled) =>
                                            router.put(module.href, { enabled }, { preserveScroll: true })
                                        }
                                    />
                                </ItemActions>
                            </label>
                        </Item>
                    ))}
                </ItemGroup>
            </FormSection>

            {monitoring && (
                <FormSection
                    title={t('Monitor')}
                    description={t(
                        'Records errors, slow pages, slow queries and jobs on every server, and mails super admins about a new error. Switched off, nothing is recorded and nothing is mailed; what was recorded stays.',
                    )}
                >
                    <Field orientation="horizontal">
                        <FieldLabel htmlFor="monitoring">{t('Record')}</FieldLabel>
                        <StateSwitch
                            id="monitoring"
                            checked={monitoring.recording}
                            onCheckedChange={(recording) =>
                                router.put(monitoring.href, { recording }, { preserveScroll: true })
                            }
                        />
                    </Field>
                    {monitoring.monitor && <TextLink href={monitoring.monitor}>{t('Open the monitor')}</TextLink>}
                </FormSection>
            )}

            {devtools && (
                <FormSection
                    title={t('Developer tools')}
                    description={t(
                        "Switches the developer tools of this installation on and off. On, you, and only super admins, see their toolbar on every page, without a key; off, they are gone for everyone, on the application's machine too. Only developer builds with APP_ENV=local have them, never production.",
                    )}
                >
                    <Field orientation="horizontal">
                        <FieldLabel htmlFor="devtools">{t('Tools available')}</FieldLabel>
                        <StateSwitch
                            id="devtools"
                            checked={devtools.shown}
                            onCheckedChange={(shown) => router.put(devtools.href, { shown }, { preserveScroll: true })}
                        />
                    </Field>
                </FormSection>
            )}
        </>
    );
}

// Every switch of the page says its state in a word right beside it, the same way in the list and in the sections.
function StateSwitch({ checked, ...props }: ComponentProps<typeof Switch> & { checked: boolean }) {
    const { t } = useTranslation();

    return (
        <span className="flex items-center gap-2 text-sm text-muted-foreground">
            {checked ? t('on') : t('off')}
            <Switch checked={checked} {...props} />
        </span>
    );
}

Modules.layout = breadcrumb('Modules');
