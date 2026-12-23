import { AppRegistry, LogBox } from 'react-native';
import { App } from './src/App';
import { name as appName } from './app.json';

// Debug builds only: its banner covers the page.
LogBox.ignoreAllLogs();

AppRegistry.registerComponent(appName, () => App);
