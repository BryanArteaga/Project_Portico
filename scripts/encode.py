#!/usr/bin/env python3
"""Codificador H.264 de Pórtico con control en caliente.

Sustituye a `gst-launch-1.0` en F5. La diferencia es un socket UNIX local que
permite cambiar el bitrate y pedir un keyframe sin reiniciar el pipeline, que
es lo que necesita el controlador de F5 y la reconexión de la tablet.

El video sale por fd 1. Todos los mensajes de texto van a stderr para no
mezclarse con el stream Annex-B.

Uso:
  python3 scripts/encode.py --node 91 --width 800 --height 1280 --fps 60 \
      --bitrate 7000 --modifier XR24:0x0200000000000901 \
      --control /tmp/portico-encode-1234.sock
"""

import argparse
import os
import socket
import sys

import gi

gi.require_version("Gst", "1.0")
from gi.repository import GLib, Gst  # noqa: E402


def alto(mensaje):
    print("[encode] %s" % mensaje, file=sys.stderr, flush=True)


class Control:
    """Servidor de comandos en un socket UNIX dentro del main loop de GLib."""

    def __init__(self, ruta, encoder, loop):
        self.ruta = ruta
        self.encoder = encoder
        self.loop = loop
        try:
            os.unlink(ruta)
        except FileNotFoundError:
            pass
        self.socket = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.socket.bind(ruta)
        self.socket.listen(4)
        self.socket.setblocking(False)
        GLib.io_add_watch(self.socket.fileno(), GLib.IO_IN, self._aceptar)

    def _aceptar(self, _fd, _condicion):
        try:
            cliente, _ = self.socket.accept()
        except OSError:
            return True
        cliente.setblocking(True)
        with cliente:
            datos = cliente.recv(4096)
        for linea in datos.decode("utf-8", "replace").splitlines():
            self._comando(linea.strip())
        return True

    def _comando(self, linea):
        if not linea:
            return
        partes = linea.split()
        orden = partes[0].upper()
        if orden == "BITRATE" and len(partes) == 2:
            try:
                kbps = int(partes[1])
            except ValueError:
                alto("bitrate inválido: %s" % partes[1])
                return
            self.encoder.set_property("bitrate", kbps)
            # El VAAPI aplica el cambio al reconfigurar; sin esto se queda con
            # el bitrate del primer GOP en algunos drivers.
            self.encoder.send_event(Gst.Event.new_reconfigure())
            alto("bitrate=%d kbps" % kbps)
        elif orden == "KEYFRAME":
            estructura = Gst.Structure.new_empty("GstForceKeyUnit")
            estructura.set_value("all-headers", True)
            estructura.set_value("count", 1)
            evento = Gst.Event.new_custom(
                Gst.EventType.CUSTOM_UPSTREAM, estructura
            )
            if not self.encoder.send_event(evento):
                alto("el encoder no aceptó el keyframe forzado")
            else:
                alto("keyframe forzado")
        elif orden == "STATUS":
            alto("bitrate actual=%d kbps" % self.encoder.get_property("bitrate"))
        elif orden == "QUIT":
            alto("saliendo por comando")
            GLib.idle_add(self.loop.quit)
        else:
            alto("comando desconocido: %s" % linea)

    def close(self):
        try:
            os.unlink(self.ruta)
        except FileNotFoundError:
            pass
        self.socket.close()


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--node", type=int, required=True)
    p.add_argument("--width", type=int, required=True)
    p.add_argument("--height", type=int, required=True)
    p.add_argument("--fps", type=int, required=True)
    p.add_argument("--bitrate", type=int, required=True)
    p.add_argument("--modifier", required=True)
    p.add_argument("--control", required=True)
    args = p.parse_args()

    Gst.init(None)
    encoder = Gst.ElementFactory.make("vah264enc", "encoder")
    if encoder is None:
        alto("vah264enc no disponible")
        return 1

    caps = (
        "video/x-raw(memory:DMABuf),format=DMA_DRM,drm-format=%s,"
        "width=%d,height=%d" % (args.modifier, args.width, args.height)
    )
    descripcion = (
        "pipewiresrc path=%d ! %s ! vapostproc ! "
        "video/x-raw(memory:VAMemory),format=NV12 ! "
        "vah264enc bitrate=%d key-int-max=%d aud=true name=encoder ! "
        "h264parse config-interval=-1 ! fdsink fd=1"
        % (args.node, caps, args.bitrate, args.fps)
    )
    alto("cadena: %s" % descripcion)

    pipeline = Gst.parse_launch(descripcion)
    if pipeline is None:
        alto("no se pudo crear el pipeline")
        return 1
    encoder = pipeline.get_by_name("encoder")

    loop = GLib.MainLoop()
    bus = pipeline.get_bus()
    bus.add_signal_watch()

    def en_bus(_bus, mensaje):
        if mensaje.type == Gst.MessageType.ERROR:
            err, debug = mensaje.parse_error()
            alto("error GStreamer: %s (%s)" % (err, debug))
            loop.quit()
        elif mensaje.type == Gst.MessageType.EOS:
            alto("fin del stream")
            loop.quit()

    bus.connect("message", en_bus)

    control = Control(args.control, encoder, loop)
    if pipeline.set_state(Gst.State.PLAYING) == Gst.StateChangeReturn.FAILURE:
        alto("no se pudo iniciar el pipeline")
        control.close()
        return 1

    alto("control en %s" % args.control)
    try:
        loop.run()
    except KeyboardInterrupt:
        pass
    finally:
        pipeline.set_state(Gst.State.NULL)
        control.close()
    alto("codificador terminado")
    return 0


if __name__ == "__main__":
    sys.exit(main())
