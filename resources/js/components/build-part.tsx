import { Alert, AlertAction, AlertDescription } from '@/components/ui/alert';
import { Button } from '@/components/ui/button';
import { useTranslation } from '@/lib/i18n';
import { pageModules } from '@/wayfinder/page-modules';
import { Component, type ComponentType, lazy, type LazyExoticComponent, Suspense } from 'react';

// The parts of a page that come with a feature, such as its MCP tokens: `wayfinder:generate` lists them among the page
// modules only for a build with the feature, so a build without it neither type-checks nor bundles them.
const modules: Partial<Record<string, () => Promise<unknown>>> = pageModules;
const loaded = new Map<string, unknown>();

function part<Props extends object>(name: string) {
    const load = modules[name];
    if (!load) {
        return undefined;
    }
    let found = loaded.get(name);
    if (!found) {
        found = lazy(() => load() as Promise<{ default: ComponentType<Props> }>);
        loaded.set(name, found);
    }

    return found as LazyExoticComponent<ComponentType<Props>>;
}

// The browser keeps a failed import of a module for the page's life and never asks for it again, so a new try loads
// the whole page anew.
function NotLoaded() {
    const { t } = useTranslation();

    return (
        <Alert variant="destructive">
            <AlertDescription>{t('app.errors.part_not_loaded')}</AlertDescription>
            <AlertAction>
                <Button variant="outline" size="sm" onClick={() => window.location.reload()}>
                    {t('app.errors.part_retry')}
                </Button>
            </AlertAction>
        </Alert>
    );
}

// A part whose chunk fails to load, such as offline or after a deploy replaced it, would otherwise take the whole page
// down with it. React catches that only in a class component.
class Loading<Props extends object> extends Component<{ name: string; props: Props }, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError() {
        return { failed: true };
    }

    render() {
        const Part = part<Props>(this.props.name);
        if (!Part) {
            return null;
        }
        if (this.state.failed) {
            return <NotLoaded />;
        }

        return (
            <Suspense>
                <Part {...this.props.props} />
            </Suspense>
        );
    }
}

/**
 * The part `name` of `resources/js/pages/parts` with the page's props, loaded on first use; nothing in a build
 * without it.
 */
export function BuildPart<Props extends object>({ name, props }: { name: string; props: Props }) {
    return modules[name] ? <Loading name={name} props={props} /> : null;
}
